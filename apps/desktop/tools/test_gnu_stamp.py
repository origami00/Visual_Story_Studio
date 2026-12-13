"""Check both Windows delivery identities on bounded synthetic PE resources."""

import struct
import unittest

from portable_pe import PackageError, app_metadata, gnu_metadata
from test_windows_portable import COMMIT, ROWS, executable, portable


# Offsets are relative to the synthetic .rsrc section in executable().
ROOT = 0x400
APP_ID = portable.APP_ID
LINEAGE = portable.full_hash(portable.json_bytes(ROWS))
GNU = f"VSS-DOWNLOAD-GNU:{COMMIT}:{LINEAGE}".encode("ascii")
MSVC = f"VSS-PORTABLE-DEV:{COMMIT}:{LINEAGE}".encode("ascii")


def stamped(resource_id, payload):
    image = bytearray(executable())
    struct.pack_into("<I", image, ROOT + 0x90, resource_id)
    struct.pack_into("<I", image, ROOT + 0xC4, len(payload))
    image[ROOT + 0x200:ROOT + 0x200 + len(payload)] = payload
    return image


class GnuStampTests(unittest.TestCase):
    def test_readers_accept_only_their_own_resource(self):
        for reader, other, number, value in (
            (app_metadata, gnu_metadata, 9001, MSVC),
            (gnu_metadata, app_metadata, 9002, GNU),
        ):
            with self.subTest(number=number):
                image = stamped(number, value + b"\0\0")
                self.assertEqual(reader(image, APP_ID), ("0.1.0", value))
                with self.assertRaises(PackageError):
                    other(image, APP_ID)

    def test_wrong_prefix_format_or_padding_is_rejected(self):
        for payload in (MSVC, GNU.upper(), GNU[:-1], GNU[:-2]+b"\0f", GNU+b"\0x"):
            with self.subTest(payload=payload), self.assertRaises(PackageError):
                gnu_metadata(stamped(9002, payload + b"\0"), APP_ID)
        with self.assertRaises(PackageError):
            app_metadata(stamped(9001, GNU + b"\0"), APP_ID)

    def test_mixed_and_missing_resource_ids_are_rejected(self):
        mixed = stamped(9001, MSVC + b"\0")
        struct.pack_into("<H", mixed, ROOT + 0x8E, 2)
        struct.pack_into("<II", mixed, ROOT + 0x98, 9002, 0x800000A0)
        for reader in (gnu_metadata, app_metadata):
            for image in (mixed, stamped(9003, GNU+b"\0")):
                with self.subTest(reader=reader), self.assertRaises(PackageError):
                    reader(image, APP_ID)


if __name__ == "__main__":
    unittest.main()
