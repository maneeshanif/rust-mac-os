//! Intel e1000 driver, TCP/IP (smoltcp) and a small HTTP client.
use crate::{io::*, sched::TICKS};
use alloc::{boxed::Box, format, string::{String, ToString}, vec, vec::Vec};
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::Ordering;
use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet};
use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::socket::{dhcpv4, tcp};
use smoltcp::time::Instant;
use smoltcp::wire::{EthernetAddress, IpCidr, Ipv4Address};

const N: usize = 16;
const BUF: usize = 2048;

#[repr(C)] #[derive(Clone, Copy)] struct RxDesc { addr: u64, len: u16, sum: u16, status: u8, err: u8, special: u16 }
#[repr(C)] #[derive(Clone, Copy)] struct TxDesc { addr: u64, len: u16, cso: u8, cmd: u8, status: u8, css: u8, special: u16 }
#[repr(C, align(16))] struct Ring<T>([T; N]);

struct E1000 { regs: u64, rx: Box<Ring<RxDesc>>, tx: Box<Ring<TxDesc>>, rx_buf: Vec<u8>, tx_buf: Vec<u8>, rx_i: usize, tx_i: usize }

impl E1000 {
    fn r(&self, reg: u64) -> u32 { unsafe { read_volatile((self.regs + reg) as *const u32) } }
    fn w(&self, reg: u64, v: u32) { unsafe { write_volatile((self.regs + reg) as *mut u32, v) } }

    /// Heap and MMIO are identity mapped, so pointers are physical addresses.
    fn find() -> Option<(Self, [u8; 6])> {
        for bus in 0..256u32 {
            for dev in 0..32u32 {
                let addr = |off: u32| 0x8000_0000 | bus << 16 | dev << 11 | off;
                let read = |off| unsafe { outl(0xCF8, addr(off)); inl(0xCFC) };
                if read(0) != 0x100E_8086 { continue; }
                let bar = read(0x10);
                if bar & 1 != 0 || bar & !0xF == 0 { return None; }
                if bar & 4 != 0 && read(0x14) != 0 { return None; } // above 4 GiB: unmapped
                let command = read(4);
                unsafe { outl(0xCF8, addr(4)); outl(0xCFC, command | 6) } // memory + bus master
                let mut n = E1000 { regs: (bar & !0xF) as u64,
                    rx: Box::new(Ring([RxDesc { addr: 0, len: 0, sum: 0, status: 0, err: 0, special: 0 }; N])),
                    tx: Box::new(Ring([TxDesc { addr: 0, len: 0, cso: 0, cmd: 0, status: 1, css: 0, special: 0 }; N])),
                    rx_buf: vec![0; N * BUF], tx_buf: vec![0; N * BUF], rx_i: 0, tx_i: 0 };
                n.w(0xD8, 0xFFFF_FFFF); // no interrupts, we poll
                n.w(0x00, n.r(0x00) | 0x40); // link up
                for i in 0..N {
                    n.rx.0[i].addr = n.rx_buf[i * BUF..].as_ptr() as u64;
                    n.tx.0[i].addr = n.tx_buf[i * BUF..].as_ptr() as u64;
                }
                let size = (N * 16) as u32;
                let rx = n.rx.0.as_ptr() as u64;
                n.w(0x2800, rx as u32); n.w(0x2804, (rx >> 32) as u32); n.w(0x2808, size);
                n.w(0x2810, 0); n.w(0x2818, N as u32 - 1);
                let tx = n.tx.0.as_ptr() as u64;
                n.w(0x3800, tx as u32); n.w(0x3804, (tx >> 32) as u32); n.w(0x3808, size);
                n.w(0x3810, 0); n.w(0x3818, 0);
                n.w(0x100, 2 | 0x8000 | 1 << 26); // receive, broadcast, strip CRC
                n.w(0x400, 2 | 8 | 0x10 << 4 | 0x40 << 12); // transmit
                let (lo, hi) = (n.r(0x5400).to_le_bytes(), n.r(0x5404).to_le_bytes());
                return Some((n, [lo[0], lo[1], lo[2], lo[3], hi[0], hi[1]]));
            }
        }
        None
    }
}

struct Rx(Vec<u8>);
struct Tx<'a>(&'a mut E1000);
impl RxToken for Rx { fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R { f(&self.0) } }
impl TxToken for Tx<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        let n = self.0;
        let i = n.tx_i;
        let r = f(&mut n.tx_buf[i * BUF..i * BUF + len.min(BUF)]);
        unsafe {
            let d = &mut n.tx.0[i];
            write_volatile(&mut d.len, len as u16);
            write_volatile(&mut d.status, 0);
            write_volatile(&mut d.cmd, 0x0B);
        }
        n.tx_i = (i + 1) % N;
        core::sync::atomic::fence(Ordering::SeqCst);
        n.w(0x3818, n.tx_i as u32);
        r
    }
}
impl Device for E1000 {
    type RxToken<'a> = Rx;
    type TxToken<'a> = Tx<'a>;
    fn receive(&mut self, _t: Instant) -> Option<(Rx, Tx<'_>)> {
        let i = self.rx_i;
        if unsafe { read_volatile(&self.rx.0[i].status) } & 1 == 0 { return None; }
        if unsafe { read_volatile(&self.tx.0[self.tx_i].status) } & 1 == 0 { return None; }
        let len = (unsafe { read_volatile(&self.rx.0[i].len) } as usize).min(BUF);
        let packet = self.rx_buf[i * BUF..i * BUF + len].to_vec();
        unsafe { write_volatile(&mut self.rx.0[i].status, 0) };
        self.w(0x2818, i as u32);
        self.rx_i = (i + 1) % N;
        Some((Rx(packet), Tx(self)))
    }
    fn transmit(&mut self, _t: Instant) -> Option<Tx<'_>> {
        (unsafe { read_volatile(&self.tx.0[self.tx_i].status) } & 1 != 0).then_some(Tx(self))
    }
    fn capabilities(&self) -> DeviceCapabilities {
        let mut c = DeviceCapabilities::default();
        c.medium = Medium::Ethernet;
        c.max_transmission_unit = 1514;
        c
    }
}

struct Request { out: Vec<u8>, sent: usize, reply: Vec<u8>, deadline: u64 }

pub struct Net {
    dev: E1000,
    iface: Interface,
    sockets: SocketSet<'static>,
    dhcp: SocketHandle,
    tcp: SocketHandle,
    pub ip: Option<Ipv4Address>,
    req: Option<Request>,
    port: u16,
}

fn now() -> Instant { Instant::from_millis(TICKS.load(Ordering::Relaxed) as i64 * 10) }

/// Parses "http://a.b.c.d:port/path".
fn parse_url(url: &str) -> Option<(Ipv4Address, u16, &str)> {
    let rest = url.strip_prefix("http://")?;
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let (ip, port) = host.split_once(':').unwrap_or((host, "80"));
    Some((ip.parse().ok()?, port.parse().ok()?, path))
}

impl Net {
    pub fn new() -> Option<Net> {
        let (mut dev, mac) = E1000::find()?;
        let iface = Interface::new(Config::new(EthernetAddress(mac).into()), &mut dev, now());
        let mut sockets = SocketSet::new(Vec::new());
        let dhcp = sockets.add(dhcpv4::Socket::new());
        let tcp = sockets.add(tcp::Socket::new(tcp::SocketBuffer::new(vec![0; 16384]), tcp::SocketBuffer::new(vec![0; 16384])));
        Some(Net { dev, iface, sockets, dhcp, tcp, ip: None, req: None, port: 49152 })
    }

    pub fn cancel(&mut self) { self.req = None; }

    /// Starts a POST of a JSON body to <url><suffix>. The reply arrives from poll().
    pub fn post(&mut self, url: &str, suffix: &str, body: &str) -> Result<(), &'static str> {
        self.send("POST", url, suffix, body)
    }
    /// Starts a GET of the URL.
    pub fn get(&mut self, url: &str) -> Result<(), &'static str> { self.send("GET", url, "", "") }

    fn send(&mut self, method: &str, url: &str, suffix: &str, body: &str) -> Result<(), &'static str> {
        if self.ip.is_none() { return Err("network has no address yet"); }
        if self.req.is_some() { return Err("a request is already running"); }
        let (ip, port, path) = parse_url(url).ok_or("url must look like http://10.0.2.2:11434/v1")?;
        if !crate::firewall::permits(&ip.to_string(), port) { return Err("blocked by the firewall"); }
        let head = format!("{method} {}{suffix} HTTP/1.0\r\nHost: {ip}:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            path.trim_end_matches('/'), body.len());
        let mut out = head.into_bytes();
        out.extend_from_slice(body.as_bytes());
        self.port = if self.port == 65535 { 49152 } else { self.port + 1 };
        let socket = self.sockets.get_mut::<tcp::Socket>(self.tcp);
        socket.abort();
        socket.connect(self.iface.context(), (ip, port), self.port).map_err(|_| "cannot connect")?;
        self.req = Some(Request { out, sent: 0, reply: Vec::new(), deadline: TICKS.load(Ordering::Relaxed) + 18_000 });
        Ok(())
    }

    /// Drives the stack. Returns the HTTP body (or an error) when a request ends.
    pub fn poll(&mut self) -> Option<Result<Vec<u8>, String>> {
        self.iface.poll(now(), &mut self.dev, &mut self.sockets);
        match self.sockets.get_mut::<dhcpv4::Socket>(self.dhcp).poll() {
            Some(dhcpv4::Event::Configured(c)) => {
                self.ip = Some(c.address.address());
                self.iface.update_ip_addrs(|a| { a.clear(); let _ = a.push(IpCidr::Ipv4(c.address)); });
                if let Some(r) = c.router { let _ = self.iface.routes_mut().add_default_ipv4_route(r); }
                log(&format!("net: address {}", c.address));
            }
            Some(dhcpv4::Event::Deconfigured) => self.ip = None,
            None => {}
        }
        let req = self.req.as_mut()?;
        let socket = self.sockets.get_mut::<tcp::Socket>(self.tcp);
        if socket.can_send() && req.sent < req.out.len() {
            req.sent += socket.send_slice(&req.out[req.sent..]).unwrap_or(0);
        }
        while socket.can_recv() && req.reply.len() < 256 * 1024 {
            let _ = socket.recv(|d| { req.reply.extend_from_slice(d); (d.len(), ()) });
        }
        let late = TICKS.load(Ordering::Relaxed) > req.deadline;
        let closed = matches!(socket.state(), tcp::State::CloseWait | tcp::State::Closed | tcp::State::TimeWait);
        if !late && !closed && req.reply.len() < 256 * 1024 { return None; }
        socket.close();
        let reply = self.req.take()?.reply;
        let split = reply.windows(4).position(|w| w == b"\r\n\r\n");
        Some(match split {
            Some(at) => {
                let head = String::from_utf8_lossy(&reply[..at]).to_string();
                let body = reply[at + 4..].to_vec();
                if head.split(' ').nth(1) == Some("200") { Ok(body) }
                else { Err(format!("{} {}", head.lines().next().unwrap_or(""), String::from_utf8_lossy(&body))) }
            }
            None if late => Err("request timed out".into()),
            None => Err("connection refused or closed (is the server running?)".into()),
        })
    }
}
