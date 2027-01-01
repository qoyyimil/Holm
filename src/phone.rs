//! Send and receive files through a phone on the same Wi-Fi. The server only lives while its panel is open.
//! The address and the adapter choice are taken from oyenza-studio (MIT).

use engine::lang::tr;
use crate::post::{News, Post};
use crate::store::Data;
use engine::phonedrop::{server::STAGING_PREFIX, token, Config, QrMatrix, Server};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

const PORT: u16 = 53531;
/// Closes by itself after this many seconds without a phone.
pub const IDLE_SECS: f64 = 600.0;

pub struct Phone {
    pub server: Server,
    pub qr: QrMatrix,
    /// true: the phone takes what is on the shelf. false: the phone sends to the PC.
    pub send: bool,
    /// Files the phone has finished taking.
    pub sent: usize,
}

pub fn inbox(d: &Data) -> Option<PathBuf> {
    if d.inbox.is_some() {
        return d.inbox.clone();
    }
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0.cast()));
        Some(PathBuf::from(s?).join("Holm"))
    }
}

pub fn start(post: Post, d: &Data, send: bool) -> Result<Phone, &'static str> {
    let ip = lan_ipv4().ok_or(tr("PC-nya belum nyambung ke Wi-Fi atau kabel LAN.", "This PC isn't on Wi-Fi or a LAN cable."))?;
    let inbox = inbox(d).ok_or(tr("Folder Downloads nggak ketemu.", "Couldn't find the Downloads folder."))?;
    // Create a temporary folder to make sure it is writable; the server removes it again when it starts.
    if !send && std::fs::create_dir_all(inbox.join(format!("{STAGING_PREFIX}0"))).is_err() {
        return Err(tr("Folder file dari HP nggak bisa dipakai. Ganti di Pengaturan.", "The phone files folder can't be used. Change it in Settings."));
    }
    let mut secret = [0u8; 16];
    if unsafe { BCryptGenRandom(None, &mut secret, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_err() {
        return Err(tr("Gagal bikin kode rahasia. Coba lagi.", "Couldn't create a secret code. Try again."));
    }
    let name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into());
    let mut cfg = Config::new(SocketAddr::new(IpAddr::V4(ip), PORT), token::base32(&secret), name, inbox);
    cfg.offering = send;
    let go = |cfg: Config| {
        let post = post.clone();
        Server::start(cfg, move |e| post.send(News::Phone(e)))
    };
    let server = go(cfg.clone())
        .or_else(|_| {
            cfg.bind.set_port(0);
            go(cfg)
        })
        .map_err(|_| tr("Port jaringannya nggak bisa dibuka.", "Couldn't open the network port."))?;
    if send {
        server.set_offer(d.shelf.clone());
    }
    let qr = QrMatrix::encode(&server.url()).ok_or(tr("QR-nya gagal dibuat. Coba lagi.", "Couldn't make the QR code. Try again."))?;
    Ok(Phone { server, qr, send, sent: 0 })
}

/// A snippet of the phone's text to show: one line, without control characters or direction overrides.
pub fn preview(text: &str) -> String {
    let hidden = |c: &char| c.is_control() || matches!(*c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    let line: String = text.trim_start().chars().take(200).map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !hidden(c)).collect();
    line.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Addresses a phone on the same network can reach: Wi-Fi first, then cable.
fn lan_ipv4() -> Option<Ipv4Addr> {
    if cfg!(feature = "demo") {
        return Some(Ipv4Addr::LOCALHOST);
    }
    adapters().into_iter().map(|(t, g, ip)| (rank(t, g, ip), ip)).filter(|r| r.0 > 0).max_by_key(|r| r.0).map(|r| r.1)
}

fn rank(if_type: u32, gateway: bool, ip: Ipv4Addr) -> i32 {
    // Private addresses only: this server is never opened on an internet address.
    if !ip.is_private() {
        return 0;
    }
    let kind = match if_type {
        IF_TYPE_IEEE80211 => 2,
        IF_TYPE_ETHERNET_CSMACD => 1,
        _ => 0,
    };
    1 + kind + if gateway { 4 } else { 0 }
}

fn adapters() -> Vec<(u32, bool, Ipv4Addr)> {
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size: u32 = 16 * 1024;
    for _ in 0..4 {
        // u64 so the structure is aligned to 8 bytes.
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        let head = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
        let r = unsafe { GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(head), &mut size) };
        if r == ERROR_BUFFER_OVERFLOW.0 {
            continue;
        }
        if r != NO_ERROR.0 {
            break;
        }
        let mut out = Vec::new();
        let mut p = head as *const IP_ADAPTER_ADDRESSES_LH;
        // SAFETY: the whole list is in `buf`, which lives until the end of this loop.
        unsafe {
            while let Some(a) = p.as_ref() {
                if a.OperStatus == IfOperStatusUp {
                    let mut u = a.FirstUnicastAddress as *const IP_ADAPTER_UNICAST_ADDRESS_LH;
                    while let Some(ua) = u.as_ref() {
                        let sa = ua.Address.lpSockaddr;
                        if !sa.is_null() && (*sa).sa_family == AF_INET {
                            let raw = (*(sa as *const SOCKADDR_IN)).sin_addr.S_un.S_addr;
                            out.push((a.IfType, !a.FirstGatewayAddress.is_null(), Ipv4Addr::from(u32::from_be(raw))));
                        }
                        u = ua.Next;
                    }
                }
                p = a.Next;
            }
        }
        return out;
    }
    Vec::new()
}
