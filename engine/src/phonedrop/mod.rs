//! Phone drop: a small web page Oyenza Studio serves on the local network while
//! the Shelf's phone panel is open. A phone scans the island's QR code, opens
//! the page in its browser, and sends files to the Shelf or saves Shelf files.
//!
//! It is not AirDrop. AirDrop needs Apple's AWDL Wi-Fi link, which Windows
//! Wi-Fi drivers can't run, so iPhones never list a Windows PC. This works
//! with any phone on the same Wi-Fi and needs no app on it.
//!
//! The design follows Windfall's phone page (MIT, github.com/UvejsGj/Windfall,
//! `docs/phone-page.md` on its `phone-page` branch):
//!
//! * a fresh secret link for every session; every route sits under it;
//! * the phone first sends the list of files (`/ask`), the person at the PC
//!   answers on the island, and only then are file bodies read;
//! * the list is binding: each upload must match the size it announced, and
//!   files land under the names the person saw (made safe for Windows);
//! * a transfer arrives whole or not at all (staged, then moved into place).
//!
//! Everything here uses `std` only, so the whole server runs in the tests on
//! any OS. The Windows crate picks the address, makes the secret and the
//! inbox folder, and shows the questions on the island.

pub mod http;
pub mod names;
pub mod qr;
pub mod server;
pub mod token;

pub use qr::QrMatrix;
pub use server::{Ask, AskFile, Config, Event, Server};

/// Short, human label for a phone from its browser's User-Agent.
pub fn device_label(user_agent: &str) -> &'static str {
    let ua = user_agent.to_ascii_lowercase();
    if ua.contains("iphone") {
        "iPhone"
    } else if ua.contains("ipad") {
        "iPad"
    } else if ua.contains("android") {
        if ua.contains("mobile") {
            "Android phone"
        } else {
            "Android tablet"
        }
    } else if ua.contains("macintosh") {
        // iPads ask for the desktop site by default and say "Macintosh".
        "iPad or Mac"
    } else if ua.contains("windows") {
        "Windows PC"
    } else {
        "Phone"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_phones() {
        let iphone = "Mozilla/5.0 (iPhone; CPU iPhone OS 27_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/27.0 Mobile/15E148 Safari/604.1";
        assert_eq!(device_label(iphone), "iPhone");
        let pixel = "Mozilla/5.0 (Linux; Android 16; Pixel 10) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0 Mobile Safari/537.36";
        assert_eq!(device_label(pixel), "Android phone");
        assert_eq!(device_label("Mozilla/5.0 (Linux; Android 16; SM-X910) AppleWebKit/537.36 Chrome/141.0 Safari/537.36"), "Android tablet");
        assert_eq!(device_label("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)"), "iPad or Mac");
        assert_eq!(device_label("curl/8.9"), "Phone");
    }
}
