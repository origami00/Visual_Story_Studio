"""Read the bounded PE metadata needed to verify a Development desktop artifact."""

import re
import struct


class PackageError(ValueError):
    pass


def require(condition, message):
    if not condition:
        raise PackageError(message)


def app_metadata(image, expected_id):
    """Read the MSVC portable stamp (RCDATA 9001)."""
    return _metadata(image, expected_id, 9001, b"VSS-PORTABLE-DEV")


def gnu_metadata(image, expected_id):
    """Read the GNU download stamp (RCDATA 9002)."""
    return _metadata(image, expected_id, 9002, b"VSS-DOWNLOAD-GNU")


def _metadata(image, expected_id, resource_id, prefix):
    """Read a single delivery identity from an unsigned x64 Windows GUI PE."""

    def unpack(fmt, offset):
        size = struct.calcsize(fmt)
        require(0 <= offset <= len(image) - size, "Truncated PE metadata.")
        return struct.unpack_from(fmt, image, offset)

    def u16(offset):
        return unpack("<H", offset)[0]

    def u32(offset):
        return unpack("<I", offset)[0]

    require(image[:2] == b"MZ", "The application is not a Windows executable.")
    pe = u32(0x3C)
    require(64 <= pe <= len(image) - 24 and image[pe:pe + 4] == b"PE\0\0", "Invalid PE signature.")
    machine, sections = unpack("<HH", pe + 4)
    optional_length, characteristics = unpack("<HH", pe + 20)
    optional = pe + 24
    require(machine == 0x8664 and 1 <= sections <= 96 and characteristics & 0x0002 and not characteristics & 0x2000,
            "The portable package requires a Windows x64 executable.")
    require(optional_length >= 152 and u16(optional) == 0x20B and u16(optional + 68) == 2,
            "The executable is not a PE32+ Windows GUI program.")
    require(u32(optional + 108) >= 5, "The PE data directories are missing.")
    resource_rva, resource_size = unpack("<II", optional + 128)
    certificate = unpack("<II", optional + 144)
    require(certificate == (0, 0), "Only an unsigned Development executable is accepted.")
    require(resource_rva > 0 and 16 <= resource_size <= 16 * 1024 * 1024, "Missing or invalid PE resources.")
    require(expected_id.encode("ascii") in image, "The executable lacks the Development identity.")

    section_start = optional + optional_length
    section_bounds = []
    for i in range(sections):
        entry = section_start + 40 * i
        _, address, length, raw = unpack("<IIII", entry + 8)
        if length:
            require(raw <= len(image) and length <= len(image) - raw, "PE section exceeds the executable.")
            section_bounds.append((address, length, raw))

    def rva_offset(address, size):
        for start, length, raw in section_bounds:
            if address >= start and address - start <= length - size:
                return raw + address - start
        raise PackageError("A PE resource points outside its recorded section.")

    resource_base = rva_offset(resource_rva, resource_size)

    def within(relative, size):
        require(0 <= relative <= resource_size - size, "PE resource directory is out of bounds.")
        return resource_base + relative

    def entries(relative):
        directory = within(relative, 16)
        named, numeric = unpack("<HH", directory + 12)
        count = named + numeric
        require(count <= 1024, "The PE resource directory has too many entries.")
        start = within(relative + 16, count * 8)
        return [unpack("<II", start + i * 8) for i in range(count)]

    def resource_dir(link):
        require(link & 0x80000000, "The PE version resource directory is malformed.")
        return entries(link & 0x7FFFFFFF)

    root = entries(0)
    versions = [link for key, link in root if key == 16]
    require(len(versions) == 1, "Expected one Windows version resource directory.")
    results = set()
    candidates = 0
    for _, version_directory in resource_dir(versions[0]):
        for _, language in resource_dir(version_directory):
            candidates += 1
            require(candidates <= 128 and not language & 0x80000000, "Invalid PE version language entry.")
            address, size = unpack("<II", within(language, 16))
            require(92 <= size <= 65536, "Invalid Windows version resource length.")
            start = rva_offset(address, size)
            total, value_size, value_type = unpack("<HHH", start)
            require(92 <= total <= size and value_size == 52 and value_type == 0,
                    "Invalid Windows version fixed file information.")
            key = "VS_VERSION_INFO\0".encode("utf-16-le")
            require(image[start + 6:start + 6 + len(key)] == key, "Missing Windows version resource key.")
            value = (start + 6 + len(key) + 3) & ~3
            require(value + 52 <= start + total, "Truncated Windows version values.")
            signature, _, file_ms, file_ls, product_ms, product_ls = unpack("<6I", value)
            require(signature == 0xFEEF04BD and (file_ms, file_ls) == (product_ms, product_ls),
                    "Windows file and product versions disagree.")
            require(file_ls & 0xFFFF == 0, "The portable package expects a three-part Windows version.")
            results.add((file_ms >> 16, file_ms & 0xFFFF, file_ls >> 16))
    require(len(results) == 1, "Expected a single consistent Windows application version.")
    raw = [link for key, link in root if key == 10]
    require(len(raw) == 1, "Missing a portable build stamp in the Windows resources.")
    names = [(key, link) for key, link in resource_dir(raw[0]) if key in (9001, 9002)]
    require(len(names) == 1 and names[0][0] == resource_id, "Missing or ambiguous delivery resource identifier.")
    stamps = resource_dir(names[0][1])
    require(len(stamps) == 1 and not stamps[0][1] & 0x80000000, "Ambiguous Development build stamp.")
    address, size = unpack("<II", within(stamps[0][1], 16))
    require(120 <= size <= 128, "Invalid Development build stamp length.")
    start = rva_offset(address, size)
    stamp = image[start:start + size].rstrip(b"\0")
    require(re.fullmatch(prefix + rb":[0-9a-f]{40}:[0-9a-f]{64}", stamp), "Invalid delivery stamp payload.")
    return ".".join(str(field) for field in results.pop()), stamp
