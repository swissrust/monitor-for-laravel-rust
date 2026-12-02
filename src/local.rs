//! Whether a request was made on the developer's own machine, and by the developer.
//!
//! Without a token, the only thing between what was recorded and a page on the internet is the
//! browser. Such a page can't read another site's answers, unless it makes its own name point
//! at `127.0.0.1` (DNS rebinding): then the browser believes the application is that page's own
//! site. The request still names the host it was made to, though, so only hosts the application
//! is known by are answered.

use std::net::IpAddr;

use laravel::http::Request;

/// Whether the request was made to the application under one of its own names, and not by a
/// page on another site. `more_hosts` are further names of the application, separated by commas.
///
/// The names are read from the request's own headers, not from `request.host()`: behind a proxy
/// the application trusts, the framework takes `X-Forwarded-Host` for the host, and on a
/// developer's machine a page in the browser can write that header.
pub(crate) fn is_asked_locally(request: &Request, more_hosts: &str) -> bool {
    let own = laravel::config::config().app.url.to_ascii_lowercase();
    let is_known = |name: &str| {
        let name = name.trim().trim_matches('"').to_ascii_lowercase();
        let host = host_of(&name).trim_end_matches('.');

        !host.is_empty()
            && (is_always_local(host)
                || host == host_of(&own)
                || more_hosts
                    .split(',')
                    .any(|allowed| allowed.trim().eq_ignore_ascii_case(host)))
    };

    let asked = match request.header("host") {
        Some(host) => host.to_owned(),
        None => request.host(),
    };
    let forwarded = request
        .header("x-forwarded-host")
        .into_iter()
        .flat_map(|hosts| hosts.split(','))
        .chain(
            request
                .header("forwarded")
                .into_iter()
                .flat_map(|parts| parts.split([',', ';']))
                .filter_map(|part| {
                    let (name, value) = part.split_once('=')?;
                    name.trim().eq_ignore_ascii_case("host").then_some(value)
                }),
        );
    let mut names = std::iter::once(asked.as_str()).chain(forwarded);

    let from_another_site = request.header("sec-fetch-site") == Some("cross-site")
        || request
            .header("origin")
            .is_some_and(|origin| !is_known(origin));

    names.all(is_known) && !from_another_site
}

/// An address can't be made to point elsewhere, and `localhost` never leaves the machine.
fn is_always_local(host: &str) -> bool {
    host == "localhost" || host.ends_with(".localhost") || host.parse::<IpAddr>().is_ok()
}

fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);

    match authority.strip_prefix('[') {
        Some(bracketed) => bracketed.split(']').next().unwrap_or_default(),
        None => authority.split(':').next().unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_of_an_address_is_read() {
        assert_eq!(host_of("https://shop.test:8443/path"), "shop.test");
        assert_eq!(host_of("http://[::1]:8000"), "::1");
        assert_eq!(host_of("[::1]:8000"), "::1");
        assert_eq!(host_of("http://user:secret@shop.test"), "shop.test");
        assert_eq!(host_of("shop.test"), "shop.test");
    }

    #[test]
    fn only_names_that_can_not_be_pointed_elsewhere_are_always_local() {
        assert!(is_always_local("localhost"));
        assert!(is_always_local("app.localhost"));
        assert!(is_always_local("127.0.0.1"));
        assert!(is_always_local("192.168.1.20"));
        assert!(is_always_local("::1"));
        assert!(!is_always_local("attacker.example"));
        assert!(!is_always_local("localhost.attacker.example"));
    }
}
