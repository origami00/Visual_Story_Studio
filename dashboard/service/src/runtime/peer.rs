use std::io;
use std::mem::{align_of, offset_of, size_of, size_of_val};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::{ptr, slice};

use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR},
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP_STATE_ESTAB, MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID,
        TCP_TABLE_OWNER_PID_CONNECTIONS,
    },
    Networking::WinSock::AF_INET,
};

const ROW_OFFSET: usize = offset_of!(MIB_TCPTABLE_OWNER_PID, table);
const ROW_BYTES: usize = size_of::<MIB_TCPROW_OWNER_PID>();
const MAX_TABLE_BYTES: u32 = 16 * 1024 * 1024;
const MAX_TABLE_READS: usize = 3;
// The Windows ABI uses a u32 header followed by naturally aligned rows.
const _: () = assert!(align_of::<MIB_TCPTABLE_OWNER_PID>() <= align_of::<u32>());
const _: () = assert!(ROW_OFFSET >= size_of::<u32>());
const _: () = assert!(ROW_OFFSET.is_multiple_of(align_of::<MIB_TCPROW_OWNER_PID>()));

/// Verify the server row of the exact TCP connection before any credentials are sent.
pub(crate) fn verify_owner(
    client: SocketAddrV4,
    listener: SocketAddrV4,
    expected_pid: u32,
) -> io::Result<()> {
    if *client.ip() != Ipv4Addr::LOCALHOST
        || *listener.ip() != Ipv4Addr::LOCALHOST
        || client.port() == 0
        || listener.port() == 0
        || expected_pid == 0
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected established IPv4 loopback endpoints and a process ID",
        ));
    }

    let mut size = 0;
    // SAFETY: a null table asks for the required capacity, and size is writable.
    let status = unsafe {
        GetExtendedTcpTable(
            ptr::null_mut(),
            &mut size,
            0,
            u32::from(AF_INET),
            TCP_TABLE_OWNER_PID_CONNECTIONS,
            0,
        )
    };
    if status != ERROR_INSUFFICIENT_BUFFER {
        return Err(table_error(status));
    }

    // The kernel snapshots a moving TCP table. Resize for concurrent growth
    // with bounded allocations and a fixed number of local API calls.
    for _ in 0..MAX_TABLE_READS {
        if size > MAX_TABLE_BYTES || (size as usize) < ROW_OFFSET {
            return Err(invalid_table());
        }
        let capacity = size;
        let mut buffer = vec![0_u32; (capacity as usize).div_ceil(size_of::<u32>())];
        // SAFETY: buffer is DWORD-aligned and has at least the supplied byte capacity.
        let status = unsafe {
            GetExtendedTcpTable(
                buffer.as_mut_ptr().cast(),
                &mut size,
                0,
                u32::from(AF_INET),
                TCP_TABLE_OWNER_PID_CONNECTIONS,
                0,
            )
        };
        match status {
            NO_ERROR if size <= capacity => {
                return verify_table(&buffer, size as usize, client, listener, expected_pid);
            }
            ERROR_INSUFFICIENT_BUFFER if size > capacity => (),
            _ => return Err(table_error(status)),
        }
    }
    Err(io::Error::other(
        "Windows TCP owner table kept growing during verification",
    ))
}

fn verify_table(
    buffer: &[u32],
    bytes: usize,
    client: SocketAddrV4,
    listener: SocketAddrV4,
    expected_pid: u32,
) -> io::Result<()> {
    if bytes < ROW_OFFSET || bytes > size_of_val(buffer) {
        return Err(invalid_table());
    }
    let count = buffer[0] as usize;
    if count > (bytes - ROW_OFFSET) / ROW_BYTES {
        return Err(invalid_table());
    }
    // SAFETY: row offset and alignment follow the checked Windows ABI. The
    // byte capacity check bounds the slice, and each row contains only u32s.
    let rows = unsafe {
        let first = buffer.as_ptr().cast::<u8>().add(ROW_OFFSET);
        slice::from_raw_parts(first.cast::<MIB_TCPROW_OWNER_PID>(), count)
    };
    let mut matches = rows.iter().filter(|row| {
        row.dwState == MIB_TCP_STATE_ESTAB as u32
            && endpoint_is(row.dwLocalAddr, row.dwLocalPort, listener)
            && endpoint_is(row.dwRemoteAddr, row.dwRemotePort, client)
    });
    if matches
        .next()
        .is_some_and(|row| row.dwOwningPid == expected_pid)
        && matches.next().is_none()
    {
        return Ok(());
    }

    Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        "Windows TCP table did not identify a unique established connection owned by the dashboard process",
    ))
}

fn endpoint_is(address: u32, port: u32, endpoint: SocketAddrV4) -> bool {
    // IP Helper supplies network-order bytes and only defines the low 16 port bits.
    address.to_ne_bytes() == endpoint.ip().octets() && u16::from_be(port as u16) == endpoint.port()
}

fn table_error(status: u32) -> io::Error {
    if matches!(status, NO_ERROR | ERROR_INSUFFICIENT_BUFFER) {
        return invalid_table();
    }
    io::Error::from_raw_os_error(i32::from_ne_bytes(status.to_ne_bytes()))
}

fn invalid_table() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid Windows TCP owner table size",
    )
}

#[cfg(test)]
mod tests {
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::time::Duration;

    use super::*;

    #[test]
    fn verifies_the_exact_established_loopback_connection() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let stream = TcpStream::connect_timeout(&address, Duration::from_secs(2)).unwrap();
        let (_accepted, remote) = listener.accept().unwrap();
        assert_eq!(stream.local_addr().unwrap(), remote);

        let (SocketAddr::V4(server), SocketAddr::V4(client)) = (address, remote) else {
            panic!("expected IPv4 loopback endpoints");
        };
        let pid = std::process::id();
        verify_owner(client, server, pid).unwrap();
        assert_eq!(
            verify_owner(client, server, pid.checked_add(1).unwrap())
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied,
        );
    }
}
