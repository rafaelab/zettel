//! Tests of `src/transport.rs` that need its private items: a child module of it, compiled with the crate.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

use super::*;

/// Answers one connection on the loopback interface with `answer`, and returns the address.
fn makeServer(answer: &'static str) -> String {
	let listener = TcpListener::bind("127.0.0.1:0").unwrap();
	let address = listener.local_addr().unwrap();
	thread::spawn(move || {
		let (mut stream, _) = listener.accept().unwrap();
		let mut request = [0; 4096];
		let _ = stream.read(&mut request);
		let _ = stream.write_all(answer.as_bytes());
	});
	return format!("http://{address}/");
}

#[test]
fn statusAndBodyAreReturned() {
	let url = makeServer("HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\nConnection: close\r\n\r\nnone");
	let request = HttpRequest { url, headers: vec![("Accept", "application/json".to_owned())] };
	let response = Http { httpsOnly: false }.get(&request).unwrap();
	assert_eq!((response.status, response.body.as_slice()), (404, &b"none"[..]));
}

#[test]
fn secretHeadersFollowNoRedirect() {
	let url = makeServer("HTTP/1.1 301 Moved\r\nLocation: http://127.0.0.1:9/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
	let request = HttpRequest { url, headers: vec![("crossref-api-key", "secret".to_owned())] };
	assert_eq!(Http { httpsOnly: false }.get(&request).unwrap().status, 301);
}

#[test]
fn plainHttpIsRefused() {
	let request = HttpRequest { url: "http://127.0.0.1:9/".to_owned(), headers: Vec::new() };
	assert!(Http::new().get(&request).is_err());
}


// --------------------------------------------------------------------------------------------- //
