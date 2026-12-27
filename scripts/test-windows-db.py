"""Isolated Windows MariaDB ZIP integration drill. Never connects to an existing instance."""
import argparse
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile
import time


def drill(bin_dir, harbor, work, monitor):
    data = work / "data"
    password = secrets.token_hex(18)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    subprocess.run([bin_dir / "mariadb-install-db.exe", f"--datadir={data}",
                    f"--port={port}", f"--password={password}"], check=True, timeout=90)

    def private_file(name, value):
        path = work / name
        path.touch()
        sid = subprocess.check_output(["whoami.exe", "/user", "/fo", "csv", "/nh"]).decode(
            "utf-8", "replace").strip().split(",")[-1].strip('"')
        subprocess.run(["icacls.exe", path, "/inheritance:r", "/grant:r", f"*{sid}:F"],
                       stdout=subprocess.DEVNULL, check=True)
        path.write_text(value + "\n", encoding="utf-8")
        return str(path)

    client_defaults = private_file("test.cnf", f"[client]\npassword={password}")
    client = [bin_dir / "mariadb.exe", f"--defaults-file={client_defaults}", "--skip-ssl", "--protocol=tcp", "-h127.0.0.1",
              f"-P{port}", "-uroot", "--batch", "--skip-column-names", "--default-character-set=utf8mb4"]

    def sql(query):
        return subprocess.check_output(client + ["-e", query],
                                       stderr=subprocess.PIPE, timeout=10).decode("utf-8").strip()

    appdata = work / "profil"
    config = appdata / "harbor" / "settings.json"
    config.parent.mkdir(parents=True)
    env = dict(os.environ, APPDATA=str(appdata), LOCALAPPDATA=str(work / "zálohy a data"))
    env.pop("HARBOR_PASSWORD_FILE", None)

    def cli(*args, expected=0):
        result = subprocess.run([harbor, *args], env=env, capture_output=True, timeout=60)
        if result.returncode != expected:
            raise RuntimeError(f"{args[0]} returned {result.returncode}: {result.stderr.decode('utf-8', 'replace')}")
        return result.stdout.decode("utf-8")

    server = subprocess.Popen([bin_dir / "mariadbd.exe", "--no-defaults", f"--datadir={data}",
                               f"--port={port}", "--bind-address=127.0.0.1,::1" if monitor else "--bind-address=127.0.0.1", "--console", "--skip-name-resolve",
                               "--innodb-buffer-pool-size=32M"], creationflags=subprocess.CREATE_NO_WINDOW)
    verified = False
    try:
        for attempt in range(35):
            if server.poll() is not None:
                raise RuntimeError("The test server exited before startup")
            try:
                actual = sql("SELECT @@datadir")
                verified = Path(actual.replace("\\\\", "\\")).samefile(data)
                break
            except subprocess.CalledProcessError as error:
                if attempt in (3, 34):
                    print(error.stderr.decode("utf-8", "replace"), flush=True)
                time.sleep(0.25)
        if not verified:
            raise RuntimeError("Refusing to use a server outside the temporary directory")
        print("Isolated MariaDB", sql("SELECT VERSION()"))
        sql("CREATE DATABASE harbor_src CHARACTER SET utf8mb4; "
            "CREATE TABLE harbor_src.sample (id INT PRIMARY KEY, label VARCHAR(50), rawdata BLOB); "
            "INSERT INTO harbor_src.sample VALUES (1,'Příliš žluťoučký',0x0001FF),(2,NULL,NULL)")
        sql("CREATE TABLE harbor_src.generated_only (g INT AS (7) VIRTUAL); "
            "INSERT INTO harbor_src.generated_only () VALUES (),()")
        print("Rows with generated columns only:", sql("SELECT COUNT(*) FROM harbor_src.generated_only"))
        profile = {"id": "test", "user": "root", "name": "Zkouška", "tls": "InsecureTestOnly",
                   "transport": {"Tcp": {"host": "127.0.0.1", "port": port}}}
        config.write_text(json.dumps({"profiles": [profile]}), encoding="utf-8")
        login = ["--profile-id", "test", "--password-file", private_file("login.txt", password)]
        if monitor:
            sql(f"CREATE USER 'harbor_probe'@'%' IDENTIFIED BY '{password}'; "
                "GRANT SELECT, PROCESS, SHOW DATABASES ON *.* TO 'harbor_probe'@'%'")

            def check_connections(count):
                subprocess.run(["cargo", "test", "--locked", "-p", "harbor-core", "--test", "windows",
                                "windows_monitor_connections", "--", "--ignored"], check=True,
                               env=dict(env, HARBOR_TEST_LOGIN=login[-1], HARBOR_TEST_PORT=str(port),
                                        HARBOR_TEST_COUNT=str(count)), timeout=240)

            check_connections(1)
            # This client uses IPv6 loopback. Both clients use the same MariaDB
            # account. The server is never bound to a non-loopback interface.
            other = subprocess.Popen([*client[:4], "-h::1", "-uharbor_probe", f"-P{port}",
                                      "--batch", "-e", "SELECT SLEEP(60)"], stdout=subprocess.DEVNULL,
                                     stdin=subprocess.DEVNULL, stderr=subprocess.PIPE,
                                     creationflags=subprocess.CREATE_NO_WINDOW)
            try:
                for _ in range(50):
                    if other.poll() is not None:
                        raise RuntimeError(other.stderr.read().decode("utf-8", "replace"))
                    if sql("SELECT COUNT(*) FROM information_schema.PROCESSLIST "
                           "WHERE USER='harbor_probe' AND HOST LIKE '%::1%'") == "1":
                        break
                    time.sleep(0.1)
                else:
                    raise RuntimeError("The second loopback client did not connect")
                check_connections(2)
            finally:
                other.terminate()
                other.wait(timeout=10)
        encryption = ["--encrypt-password-file", private_file("zip.txt", secrets.token_hex(18))]
        print(cli("backup", *login, *encryption, "--databases", "harbor_src", "--keep", "2"))
        folder = Path(env["LOCALAPPDATA"]) / "harbor" / "backups"
        archive, = folder.glob("*.zip")
        assert archive.name in cli("backups")
        manifest = json.loads(cli("inspect", archive, "--json"))
        print("Rows in manifest:", manifest["databases"][0]["rows"])
        assert manifest["encrypted"] and manifest["databases"][0]["rows"] == 4
        cli("verify", archive, expected=1)
        print(cli("verify", archive, *encryption))
        restore = ["restore", archive, *login, *encryption, "--database", "harbor_src", "--target", "harbor_dst"]
        print(cli(*restore, "--dry-run"))
        assert sql("SHOW DATABASES LIKE 'harbor_dst'") == ""
        print(cli(*restore))
        query = "SELECT id,HEX(label),HEX(rawdata) FROM {}.sample ORDER BY id"
        assert sql(query.format("harbor_src")) == sql(query.format("harbor_dst"))
        assert sql("SELECT COUNT(*) FROM harbor_dst.generated_only") == "2"
        assert sql("SELECT SUM(g) FROM harbor_dst.generated_only") == "14"
        profile["read_only"] = True
        config.write_text(json.dumps({"profiles": [profile]}), encoding="utf-8")
        cli(*restore, "--replace", expected=1)
        cli(*restore, "--replace", "--dry-run")
        print("Windows backup and restore checks passed.")
    finally:
        if verified and server.poll() is None:
            try:
                sql("SHUTDOWN")
                server.wait(timeout=20)
            except (subprocess.SubprocessError, OSError):
                pass
        if server.poll() is None:
            server.terminate()
            server.wait(timeout=15)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bin_dir", type=Path, help="bin directory from a MariaDB Windows ZIP")
    parser.add_argument("--harbor", type=Path, default=Path("target/release/harbor-tui.exe"))
    parser.add_argument("--monitor", action="store_true", help="Check own and same-account connections on two IPs")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="harbor-drill-", dir=Path("target").resolve()) as temp:
        drill(args.bin_dir.resolve(), args.harbor.resolve(), Path(temp), args.monitor)
