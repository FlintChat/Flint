"""One-time, offline handoff of the Android feed to the root-owned publisher."""
import argparse
from contextlib import ExitStack
import os
import pwd
import stat


def repair(web, legacy_uid, apply=False):
    """Check both directories before changing either. Requires stopped writers."""
    if legacy_uid <= 0:
        raise ValueError("Invalid flintprod uid")
    with ExitStack() as stack:
        def directory(parent, name, allowed):
            fd = os.open(name, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=parent)
            stack.callback(os.close, fd)
            info = os.fstat(fd)
            if info.st_uid not in allowed or info.st_mode & 0o7022:
                raise ValueError(f"Unexpected owner or unsafe permissions on {name}")
            return fd, info

        native, parent_info = directory(web, "orbitchat-native", {0})
        feed, before = directory(native, "android", {0, legacy_uid})
        releases, previous = directory(feed, "releases", {0, legacy_uid})
        targets = [(native, "android", feed, before), (feed, "releases", releases, previous)]

        def check(parent, name, fd, original, uid):
            current = os.fstat(fd)
            entry = os.stat(name, dir_fd=parent, follow_symlinks=False)
            if (not os.path.samestat(entry, original) or current.st_uid != uid
                    or current.st_gid != original.st_gid or current.st_mode != original.st_mode):
                raise ValueError(f"{name} changed during handoff")

        for _, name, _, info in targets:
            print(f"{name}: uid={info.st_uid} gid={info.st_gid} mode={stat.S_IMODE(info.st_mode):04o}")
        if not apply:
            return

        changed = []
        try:
            check(web, "orbitchat-native", native, parent_info, 0)
            # Operate only on pinned descriptors. Secure the parent before its child.
            for parent, name, fd, original in targets:
                check(parent, name, fd, original, original.st_uid)
                if original.st_uid == legacy_uid:
                    os.fchown(fd, 0, -1)
                    changed.append(fd)
                    os.fsync(fd)
            for parent, name, fd, original in targets:
                check(parent, name, fd, original, 0)
            check(web, "orbitchat-native", native, parent_info, 0)
        except BaseException:
            for fd in reversed(changed):
                os.fchown(fd, legacy_uid, -1)
            raise
        print(f"Verified root ownership. Changed {len(changed)} directories.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apply", action="store_true", help="Apply after stopping both publishers")
    args = parser.parse_args()
    if args.apply and os.geteuid() != 0:
        parser.error("--apply requires root on the feed host")
    web = "/var/www/html"
    if os.path.realpath(web) != web:
        raise ValueError("Unexpected web root")
    fd = os.open(web, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        # Match the existing installed publisher's precondition. Do not change the web root.
        info = os.fstat(fd)
        if (info.st_uid, info.st_gid, stat.S_IMODE(info.st_mode)) != (1000, 1001, 0o755):
            raise ValueError("Unexpected web root ownership or permissions")
        repair(fd, pwd.getpwnam("flintprod").pw_uid, args.apply)
    finally:
        os.close(fd)


if __name__ == "__main__":
    main()
