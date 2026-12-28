# Ověření a balení Harboru

## Harbor 0.8.0

[Původní review](REVIEW-WINDOWS.md) · [MSI a ZIP pro Windows](WINDOWS.md#sestavení-a-kontrola)

| Prostředí | Ověření | Hranice ověření |
| --- | --- | --- |
| Windows x64, Rust 1.88.0 MSVC | 190 úspěšných testů, žádný neúspěšný, 13 standardně vynechaných. Formátování, Clippy, spuštění desktopu v demu a kontrola tabulky spojení v okně 1280 × 800. | Ověření jednoho počítače a jeho uživatelského prostředí. |
| Windows, volitelné testy | Vytvoření, úprava, výpis a odstranění dočasné úlohy, uložení a odstranění testovacího pověření. Stav běžící služby, místo na disku, dotaz do protokolu událostí. Zápis a záloha konfigurace v dočasném adresáři. | Testy nezastavují ani nerestartují službu na počítači. Oprávnění k ovládání konkrétní služby závisí na instalaci. |
| MariaDB 11.4.5, Windows | V izolované databázi nejdřív 1 klient, poté 2 klienti stejného účtu z 127.0.0.1 a ::1. Počty sedí a pokus ukončit monitor vlastní akcí je odmítnut. Šifrovaná záloha, ověření a obnova čtyř řádků včetně generovaných sloupců. | Test přes TCP bez TLS na místních rozhraních. Lze opakovat volbou --monitor podle návodu pro Windows. |
| Windows Installer | Kontrola identity a verze v databázi MSI, porovnání zabalených souborů s originály, vytvoření administrativního obrazu a spuštění obou klientů s --version. | Bez registrace produktu v profilu, bez interaktivního upgradu a bez podpisu vydavatele. WiX dark při dekompilaci hlásí DARK1059 u standardních událostí dialogů, získané soubory odpovídají originálům. |
| Ubuntu 24.04 ve WSL | 196 úspěšných testů, žádný neúspěšný, 17 standardně vynechaných. Clippy, PTY, znovupoužití procesu, zkrácený test časového limitu a odmítnutí nepovolených zpráv. | Zkrácený test nečeká hodinu. |
| AlmaLinux 9.9 x86_64, před opravami z review | V izolovaném uživatelském jmenném prostoru sestaveny a nainstalovány oba RPM. Kontrola SHA-256, rpm -V, verze aplikací. V jednom pomocném procesu na klienta a režim se ověřilo čtení logu a konfigurace, zápis do dočasného adresáře a opakované čtení. Režim jen pro čtení zápis odmítl. | Pomocný proces spuštěn přímo uvnitř izolovaného prostředí. Bez systémového dialogu polkit, živého systemd a ověření pravidel SELinux na cílovém počítači. |

### Ověření po [review PR 10](https://github.com/tondakrap-cmd/harbor/pull/10#issuecomment-8133064918)

- Ve WSL druhý proces stejného uživatele dokázal otevřít původní zkušební rouru.
  Po opravě stejný test otevření odmítl a oprávněný klient pokračoval ve stejné relaci.
  Oba sestavené programy v izolovaném uživatelském prostoru odmítly spuštění
  pomocníka přes roury. Přes socket prošlo opakované čtení, kontrola zákazu
  zápisu v režimu jen pro čtení i ukončení po odpojení.
- Testy pokrývají čtení konfigurace bez ověření, odmítnutí voleb pro načítání
  knihoven, spuštění zkušebního validátoru pod nenulovým UID a zachycení chyby
  při zrušení ověření.
- Windows PowerShell se simulovanou službou ověřil pomalé zastavení při restartu,
  vypršení limitu i odmítnutí oprávnění. Samostatný proces uklidil kopii MSI po
  skončení simulovaného instalátoru. Skutečný Plánovač úloh vrátil výsledek
  zkušební úlohy, kterou test dohledal podle původního ID a následně odstranil.

### Skutečný pkexec a `ptrace_scope=0`

Jednorázový AlmaLinux 9.9 ve WSL se systemd, polkitem, `pkexec` a MariaDB 10.5.29,
běžný uživatel ve skupině `wheel`, `kernel.yama.ptrace_scope=0`. Zkušební program
volal stejný `HostWorker` jako oba klienti.

- Čtení chybějící konfigurace proběhlo bez výzvy. Přerušená výzva i chybné heslo
  skončily chybou. Po jednom správném hesle prošlo opakované čtení protokolu, zápis
  konfigurace a restart služby bez další výzvy. Server poté hlásil novou hodnotu.
- Kontrola přes `setpriv` spustila skutečný `mariadbd` a odmítla neznámou volbu.
  Dočasné soubory ani pomocný proces po skončení nezůstaly.
- Cizí proces stejného uživatele získal přes `pidfd_getfd` kopii socketu klienta
  bez ochrany. U klienta s `PR_SET_DUMPABLE=0` dostal `EPERM`.
- Uložení, čtení a odstranění hesla v GNOME Keyring funguje i s touto ochranou.
- Ověřovala se textová výzva `pkttyagent`. Grafický dialog, SELinux v režimu
  enforcing a KWallet zbývá ověřit na pracovní stanici.

### Kontrola přihlášení na pracovní stanici AlmaLinuxu

U místního profilu vyberte pkexec a uložte ho. Po připojení otevřete **Proměnné**.
Pokud `zz-harbor.cnf` chybí nebo je čitelný, nečekejte výzvu k ověření.
Otevřete protokol služby, potvrďte systémovou výzvu a opakovaně obnovte čtení logu.
Při použití stejného připojení nemá každé obnovení žádat další potvrzení.
Odpojte se nebo nechte správcovskou relaci 60 minut nečinnou.
Další požadavek vyžaduje nové ověření podle pravidel stanice.
Při odmítnutí se má zobrazit chyba a žádný zápis se nemá automaticky opakovat.

## Harbor 0.7.0: doložené dílčí kontroly

| Oblast | Co prošlo | Hranice ověření |
| --- | --- | --- |
| Provozní události | MariaDB 10.11.14 s plným i omezeným účtem, včetně skutečného čekání na `GET_LOCK`. | U nových pravidel pro replikaci a Galeru pouze připravená testovací data, ne živý cluster. |
| Čtení staršího archivu | U archivu **Harbor Demo** z běhu níže ukázal `target/debug/harbor-tui inspect` v textu i přes `--json` počet 472 řádků. `verify` potvrdilo 28 příkazů a shodu součtů. | Místní kontrola jediného ZIP, nikoli zkouška obnovy. |
| Zálohy a obnova | Na MariaDB 10.11.14 proběhla záloha a skutečná obnova nešifrovaného i šifrovaného archivu. `--replace --dry-run` ponechalo cíl beze změn. | Nezaručuje obnovitelnost jiných archivů ani atomickou obnovu. Viz [provozní postup](OPERATIONS.md#kontrola-před-obnovou). |
| Obnova při `--autocommit=0` | MariaDB 10.11.14: po uzavření spojení obnovy ukázalo druhé spojení před opravou `[]`, po doplnění závěrečného `COMMIT` hodnoty `[11, 22]`. | Ověřen poslední `INSERT` do InnoDB bez následného DDL. Celá obnova není jedna transakce. |
| CLI `--keep 1` | MariaDB 10.11.14: po odebrání `SELECT` na jedné ze dvou tabulek obsahovala nová záloha jedinou tabulku. Původní archiv s oběma tabulkami zůstal zachován. | [Pozastavené promazávání](OPERATIONS.md#kdy-se-staré-zálohy-nemažou) může vést k růstu adresáře i při úspěšných zálohách. |
| TUI se skutečnou vývojovou DB | `SELECT COUNT(*)` nad objednávkami vrátil 120. Kontrola obnovy uvedla 472 řádků a nevytvořila cílovou databázi. | Ověřena kontrola bez zápisu, nikoli vlastní obnova přes TUI. |
| TUI a DEB | Na samostatné pracovní kopii v průběhu vývoje prošly přímý test PTY a `bash scripts/test-deb.sh`. | Zrychlené sestavení s `opt-level=0` a vypnutým LTO. Bez instalace; nejde o kontrolu finálních balíčků ani výsledek celé CI. |

Instalace v Podmanu, upgrade balíčků, SSH/tmux a nativní RPM nebyly v této
sérii ověřeny. Verze s revizí balíčku je `0.7.0-1`.

## Harbor 0.6.1: doložený lokální běh (27. 12. 2026)

Výsledky vývojové instance a CLI, nikoli celé testovací matice:

| Kontrola | Výsledek |
| --- | --- |
| [Vývojová MariaDB](../scripts/dev-db.sh) | MariaDB **10.11.14**, soukromý Unix socket `.test-data/dev-db/mariadb.sock`, TCP vypnuté. Opakované `start`, `seed`, `stop` a zachování dat po restartu prošly. |
| `backup` v Harboru 0.6.1 | Přes profil **Harbor Demo** se podařilo zálohovat `harbor_demo`: **472 řádků** (`customers` 12, `products` 10, `orders` 120, `order_items` 240, `payments` 90). [Ukázková data](../scripts/dev-db.sql) zahrnují i pohled `order_summary`. |
| `verify` | Archiv prošel kontrolou: **28 SQL příkazů**, kontrolní součty souhlasí. Jde o lokální kontrolu archivu, nikoli provedení SQL nebo zkoušku obnovy. |

Tento běh nezahrnoval test GUI ani celou integrační sadu. Nedokládá
instalaci či upgrade balíčků, funkčnost na jiných verzích MariaDB ani průchod
oběma rozhraními. Následující postupy **nejsou záznamy úspěšných běhů**.

### Jak lokální kontrolu zopakovat

Na Ubuntu 24.04 potřebujete `mariadb-server-core`, `mariadb-client-core`,
`tmux`, `python3` a `flock`. Z kořene repozitáře jako běžný uživatel:

```bash
cargo build --locked -p harbor-tui
bash scripts/dev-db.sh start
bash scripts/dev-db.sh status
XDG_CONFIG_HOME="$PWD/.test-data/dev-db/config" ./target/debug/harbor-tui \
  backup --profile "Harbor Demo" --databases harbor_demo --dir "$PWD/.test-data/dev-db/backups"
./target/debug/harbor-tui backups --dir "$PWD/.test-data/dev-db/backups"
```

Do `./target/debug/harbor-tui verify CESTA_K_ZIP` dosaďte cestu k právě
vytvořenému souboru. Uvedené počty platí pro původní ukázková data.
`seed` nevrací upravená data do původního stavu. Po odpojení klientů lze
instanci zastavit přes `bash scripts/dev-db.sh stop`. Viz [návod ke spuštění](../README.md#vývojová-mariadb-bez-tcp).

## Kontroly aktuální verze

Se spuštěnou [vývojovou MariaDB](../README.md#vývojová-mariadb-bez-tcp)
lze zvlášť spustit test provozních událostí. Použije stejný soukromý socket
pod účtem správce instance a účtem `harbor_dev`; nemění tabulky:

```bash
cargo test --locked -p harbor-core --lib dev_db_triage_uses_global_counters_and_reports_limited_access -- --ignored
```

### Automatické kontroly

[Workflow](../.github/workflows/checks.yml) pro push a pull request běží na
Ubuntu 24.04 s Rustem 1.88.0. Po instalaci závislostí z [README](../README.md)
lze jeho základní kontroly spustit takto:

```bash
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --workspace
python3 scripts/test-pty.py
```

- [Testy jádra](../crates/harbor-core/tests/) zahrnují i níže uvedené integrace.
  Testy s `#[ignore]` se při běžném spuštění přeskočí.
- Testy [desktopu](../crates/harbor-desktop/src/ui/tests.rs) vykreslují 14 obrazovek
  ve 4 motivech při 1024 × 720 a 1440 × 960 do kontextu egui. Testy
  [TUI](../crates/harbor-tui/src/ui/tests.rs) používají terminálový buffer,
  5 motivů, režimy 16/mono/truecolor a rozměry 80 × 24, 120 × 35 a 60 × 20.
  Jednotlivé testy pokrývají i minimum 56 × 16.
- [Test PTY](../scripts/test-pty.py) spouští `target/debug/harbor-tui`
  (lze přepsat `HARBOR_TUI_BINARY`). Kontroluje menu, změnu velikosti, úklid
  po Ctrl+C/SIGINT/SIGTERM/SIGHUP a odmítnutí provozu bez TTY.
- CI navíc spustí `cargo fetch --locked`, offline sestavení DEB a
  [kontrolu rozbalených balíčků](../scripts/test-deb.sh). Nespouští ignorované
  testy, instalaci, SSH/tmux, RPM ani skutečnou desktopovou relaci.

## Integrace mimo běžné CI

Spouštějte jednotlivě z kořene přes `bash scripts/…`. První čtyři skripty
potřebují rootless Podman a přístup k obrazům. Používají testovací účty,
vytvářejí a mažou data nebo mění stav služeb. Nepoužívejte produkční server,
vlastní sockety ani vývojovou DB výše. Skripty nastavují
`CARGO_HOME="$PWD/.build-tools/cargo"`; tato cache není v gitu.

| Skript | Prostředí a rozsah |
| --- | --- |
| [test-instances.sh](../scripts/test-instances.sh) | MariaDB **10.5, 10.11, 11.4** bez TCP; sockety pod `.test-data` a kontrolní tabulka `harbor_test_guard.instance`. Čtení a zápisy, účty, údržba, zálohy a obnova. Nakonec porovnání 10.11 proti 11.4. |
| [test-tls.sh](../scripts/test-tls.sh) | MariaDB 10.11 a 11.4, OpenSSL, testovací CA, ověření identity a chybných údajů; `127.0.0.1:33316` a `:33317`. |
| [test-host.sh](../scripts/test-host.sh) | AlmaLinux 9 se systemd, SSH a MariaDB, stav služby, logy, změna konfigurace a restart; `127.0.0.1:2222` a `:33318`. |
| [test-replication.sh](../scripts/test-replication.sh) | Primár a replika 11.4 na vlastní síti, bez publikovaných portů. Obnovuje historii binlogů a nastavení replikace; zkouší také zámky, statistiky a konzoli. |
| [test-keyring.sh](../scripts/test-keyring.sh) | Dočasný domov, soukromá relace `dbus-run-session`, `gnome-keyring-daemon`. Připojení k DB zkouší pouze s platným `HARBOR_TEST_HOST_DB_PORT` (např. `33318` s běžícím testem hostitele). |

Po `test-instances.sh` lze spustit [testy obnovy a retence](../crates/harbor-core/tests/backup.rs).
Potřebují izolovanou instanci s kontrolní tabulkou; mění databáze i oprávnění.
Pro reprodukci chyby posledního zápisu musí být server spuštěn s `--autocommit=0`;
samotný příkaz níže to nenastaví. `HARBOR_TEST_CLI` přidá kontrolu přes sestavenou binárku:

```bash
cargo build --locked -p harbor-tui
HARBOR_TEST_SOCKET="$PWD/.test-data/mariadb-10.11/run/mariadb.sock" \
  HARBOR_TEST_CLI="$PWD/target/debug/harbor-tui" \
  cargo test --locked -p harbor-core --test backup -- --ignored
```

Kontejnery mohou zůstat spuštěné. Po práci zkontrolujte `podman ps`
a zastavte vlastní testovací kontejnery. U `test-instances.sh` jsou tři:
`harbor-test-10-5`, `harbor-test-10-11`, `harbor-test-11-4`.

## Balíčky

[build-info.py](../scripts/build-info.py) čte verzi z [Cargo workspace](../Cargo.toml)
a revizi z [packaging/revision](../packaging/revision). [package.sh](../scripts/package.sh) vyžaduje
x86_64, závislosti pro oba klienty, Python 3, `rg` a buď `dpkg-deb` na
Ubuntu 24.04, nebo `rpmbuild` na AlmaLinux 9. Pro offline sestavení nejprve
naplňte stejnou cache jako v CI:

```bash
python3 scripts/build-info.py --release
cargo fetch --locked
CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" bash scripts/package.sh
```

Bez nastaveného `CARGO_HOME` používá skript `.build-tools/cargo`. Každý systém
vytvoří jen vlastní formát, zvlášť `harbor` a `harbor-tui`, v
`dist/<ID>-<VERSION_ID>/` spolu se `SHA256SUMS` a `BUILD-INFO.json`.
Skript kontroluje verze binárek i balíčků a nepřítomnost desktopových
závislostí v TUI. Kontrolní součty patří konkrétní dvojici balíčků.
`--release` zde vypíše `0.7.0-1`; binárky hlásí verzi bez revize.

Na Ubuntu spusťte po sestavení `bash scripts/test-deb.sh`. Bez instalace
ověří součty a metadata, rozbalí oba DEB, zkontroluje verze, seznamy licencí,
ikonu a desktopový soubor a spustí TUI v PTY se zkušební konfigurací.

Další postupy vyžadují Podman. [Společný výběr balíčků](../scripts/package-test.sh)
pro instalační testy, upgrade a SSH bere bez argumentu obě distribuce. Pro
jediný cíl předejte například `bash scripts/smoke-packages.sh ubuntu` nebo
zvolte `almalinux`. Je-li odpovídajících sestavení více, použijte přesný
název adresáře bez `dist/`, např. `almalinux-9.8`.

| Nástroj | Co lze a nelze ověřit |
| --- | --- |
| [build-ubuntu.sh](../scripts/build-ubuntu.sh) | Sestavení DEB v Ubuntu 24.04 s připravenou `.build-tools/cargo`. [Režim `--repackage`](../scripts/repackage-ubuntu.sh) mění metadata DEB při shodné verzi a otisku zdrojů. Vyžaduje původní dvojici a její součty, nepovolí snížení revize a ověřuje nezměněné binárky. |
| [smoke-packages.sh](../scripts/smoke-packages.sh) | Samostatná instalace TUI a PTY, desktop a Xvfb, reinstalace stejné verze a odstranění. Nejde o upgrade mezi verzemi. |
| [prepare-upgrade-fixture.sh](../scripts/prepare-upgrade-fixture.sh), [test-upgrade.sh](../scripts/test-upgrade.sh) | Výchozí balíčky mají **aktuální verzi se syntetickou revizí 0** a zástupné programy. Testuje se jejich výměna správcem balíčků a zachování zkušebních nastavení včetně staršího profilu, nikoli migrace ze skutečného minulého vydání. |
| [test-ssh-tmux.sh](../scripts/test-ssh-tmux.sh) | Aktuální TUI přes SSH s PTY a přes tmux; soukromý SSH server v kontejneru bez publikování portu na hostiteli. |

Pro úplné posouzení vydání je třeba zvlášť doložit instalaci, upgrade a odstranění
na obou distribucích, samostatné TUI přes SSH a tmux, GUI v X11/Wayland
(včetně LXQt a HiDPI), reálné pracovní postupy v obou UI a chování při výpadku
serveru. Do výsledků patří verze, prostředí, příkaz, výsledek a případná omezení.
Soubory pod `dist/` a `.test-data/` jsou [ignorované gitem](../.gitignore).

## Archiv: původní ověření 0.1.0, revize balení 2

Následuje dobový záznam z 31. 10. 2026 v původním znění. Údaje o počtu testů,
funkcích, verzích, dostupnosti logů a balíčcích platí pro tehdejší prostředí.
**Nejde o důkaz ověření Harboru 0.6.1.**

<details>
<summary>Zobrazit historický záznam</summary>

# Stav ověření Harboru

Průběžný záznam, 31. 10. 2026. Implementace ani existence balíčku sama o sobě
neznamená splnění celé cílové matice. Tento soubor se aktualizuje podle výsledků.

## Prostředí a závislosti

- Vývoj: skutečný AlmaLinux 9.8, x86_64, glibc 2.34.
- DEB build a testy workspace: izolovaný Ubuntu 24.04.5 LTS, x86_64, glibc 2.39.
- Rust/Cargo 1.88.0 nainstaloval uživatel. Přímé závislosti mají přesné verze,
  skutečně vyřešené tranzitivní závislosti jsou v Cargo.lock. Workspace se přeložil.
- eframe 0.31.1, Ratatui 0.29.0 / Crossterm 0.28.1, Tokio 1.44.2, SQLx 0.8.6
  s MySQL a rustls. TUI ani core nezávisí na GUI. Profily neobsahují hesla.
- Síť, vytváření socketů, přístup k X serveru a uživatelské namespaces jsou
  v prostředí agenta omezené. Uživatel stáhl závislosti do projektové cache a
  spustil integrační skripty mimo toto omezení. Logy jsou v `.test-data`.
- Původní systémová MariaDB 10.5 nebyla použita jako důkaz cílové kompatibility.
  Pokus založit samostatnou instanci v `.test-data/native` narazil na zákaz
  vytváření socketu; systémový server ani jeho konfigurace nebyly změněny.

## Provedené kontroly

| Kontrola | Výsledek a rozsah |
| --- | --- |
| `cargo check --workspace --offline` | Prošlo na AlmaLinux 9.8. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Prošlo; opakuje se po změnách. |
| Testy workspace | 12 testů domény, konfigurace, asynchronního stavu a obou UI prošlo na AlmaLinux i Ubuntu; síťové integrační testy jsou výslovně ignorované v běžném běhu a spouštějí se zvlášť. |
| GUI vykreslení do egui kontextu | Všech 6 obrazovek, 4 skiny, 1024×720 a 1440×960; zachování rozpracované hodnoty a výběru. Není to kontrola DPI ani vizuální shody. Uživatel potvrdil otevření skutečného desktopového okna v demo režimu. |
| TUI testovací buffer | Všech 6 obrazovek, 5 motivů, truecolor/16/mono, 80×24, 120×35 a malý terminál; stav formuláře, nabídka a výchozí zrušení potvrzení. |
| Skutečné TUI v PTY | `scripts/test-pty.py`: běh binárního souboru, resize, Ctrl+C, SIGINT, SIGTERM, SIGHUP; obnovení termios, alternativní obrazovky a kurzoru. Bez TTY končí s vysvětlením a nenulovým kódem. |
| MariaDB 10.11.19 | Uživatel spustil `test-instances.sh`, uložený log potvrzuje úspěch. Izolovaný kontejner bez TCP, projektový socket a kontrolní tabulka. |
| MariaDB 11.4.13 | Stejný integrační test prošel, viz `.test-data/mariadb-11.4/test.log`. |
| Rozsah databázových testů | Skutečný přehled, vytvoření DB s uvozovaným identifikátorem, detail tabulek s českým názvem, vytvoření účtu s apostrofem, GRANT/REVOKE s doslovným podtržítkem a odmítnutím přístupu k sousední databázi, změna hesla s apostrofem a lomítkem, chybné heslo, omezený účet a odmítnutý zápis, odmítnutí změněného cíle KILL QUERY, ukončení připraveného dotazu a následný SELECT ve stejné relaci. Závěrečné běhy prošly na obou verzích. |
| TLS | Test prošel na MariaDB 10.11 i 11.4: správná CA a identita, odmítnutí chybné CA i identity, špatné heslo a explicitní nešifrovaný režim. Uživatel spustil `test-tls.sh`; uložené logy potvrzují úspěch. |
| RPM | Revize 2 obou balíčků sestavena nativně na AlmaLinux 9.8. V čistém kontejneru prošla samostatná instalace TUI a jeho PTY test, společná instalace s desktopem, načtení runtime knihoven, spuštění GUI v Xvfb, reinstalace stejné verze a odinstalace se zachováním uživatelského souboru. |
| DEB | Revize 2 obou balíčků vytvořena na Ubuntu 24.04 se zachováním původních nativních binárek po bajtech. V čistém Ubuntu prošly stejné instalační a provozní kontroly jako RPM, včetně GUI v Xvfb. |
| Shoda vydání | Obě nativní sestavení aplikace 0.1.0 mají shodný hash zdrojů `15ac6d02c3ecdc3b99592151ea0c6dddc7a70767ec077459003deea55ee91ca1`. Revize balení je oddělená v `packaging/revision` a BUILD-INFO.json. Samotná shoda hashů nepotvrzuje funkčnost instalace. |
| Ubuntu s LXQt | Očekávaná funkčnost: aplikace podporuje X11/Wayland a nevyžaduje konkrétní desktop. Skutečná relace LXQt zatím nebyla testována. |
| SSH a tmux | Na Ubuntu i AlmaLinux prošlo nainstalované samostatné TUI v místním tmux, přes skutečné SSH s PTY i v tmux přes SSH. Testy mění velikost, navigují a ověřují ukončení a obnovu terminálu. SSH poslouchá jen uvnitř testovacího kontejneru, bez publikovaných portů. |
| Aktualizace balíčků | `test-upgrade.sh` prošel na obou distribucích. Přechod na revizi 2 automaticky doinstaloval XKB knihovnu, nainstalované TUI znovu prošlo PTY testem a profily i motivy zůstaly po aktualizaci i následné odinstalaci zachované. Pro RPM se používá níže popsaný kontrolní předchozí balíček. |

Databázové testy objevily a pomohly opravit rozdíl mezi prázdným heslem a
nepředaným heslem v SQLx, binární kolace metadat účtů a příkaz `Execute` u
připravených běžících SQL. Jsou to skutečně provedené testy, nikoli závěr z kompilace.

První spuštění nainstalovaného GUI v čistém Ubuntu odhalilo chybějící runtime
knihovnu `libxkbcommon-x11.so.0`. Tuto knihovnu načítá grafický backend přes `dlopen`,
takže se neobjeví jako běžná ELF závislost v `ldd`. Receptury DEB/RPM ji nyní
vyžadují výslovně; instalační test kontroluje načtení runtime knihoven i spuštění
GUI v Xvfb. Knihovna není závislostí TUI. Staré balíčky se uchovávají v
`previous-revision` a aktuální instalátory mají revizi 2, aby fungovala aktualizace.
Na AlmaLinuxu instalační test odhalil i chybný název balíčku Waylandu; receptura
už používá ověřený `libwayland-client`. Opakovaný čistý instalační test prošel.

`test-upgrade.sh` ověřuje balicí aktualizaci z revize 1 na 2. Pro DEB používá
původní skutečné balíčky. Původní desktopové RPM mělo nesplnitelnou závislost
Waylandu, proto pro RPM slouží výslovně označený kontrolní předchozí balíček:
`prepare-upgrade-fixture.sh` zabalí nativní AlmaLinux binárky s verzí 0.1.0-1,
opraveným názvem Waylandu a bez nové XKB závislosti. Je to test přechodu verzí,
automatického doplnění závislosti a zachování konfigurace, nikoli historického
vydání s jinou implementací aplikace. Výsledky obou aktualizačních testů potvrzují
závěrečné řádky `PASS revision 1 to 2 upgrade` v `dist/*/upgrade.log`.

## Zbývající kontroly a omezení

- Skutečné GUI ve všech skinech, 1024×720/1440×960, HiDPI, klávesnice, X11/Wayland.
  Spuštění agentem selhalo na XOpenDisplayFailed; uživatel potvrdil otevření okna
  ve svém prostředí. Snímky návrhů nejsou důkazem běhu aplikace.
- Ruční porovnání obou skutečných UI se serverem, včetně zápisových dialogů;
  integrační test zatím ověřuje sdílené jádro.
- Výpadek serveru během čtení i zápisu; časový limit zápisu má neurčitý výsledek
  a před opakováním vyžaduje ověření. Během zápisu klient nepřepíná server.
- Simulovaná I/O chyba a panic v TUI; běžné ukončení, signály a SSH/tmux jsou ověřené.
- Demo zatím simuluje jen vytvoření DB/účtu a KILL QUERY; jiné zápisy odmítá.
- Hesla nejsou zapamatována v systémovém úložišti. Automatické přihlášení neexistuje.
- Změna hesla podporuje pouze ověřený samostatný mysql_native_password;
  vícenásobné nebo neznámé mechanismy odmítá. Bez práva číst autentizační metadata
  se operace neprovede.
- Mezi opakovanou kontrolou cíle a KILL QUERY zůstává krátké neatomické časové okno;
  server neposkytuje podmíněné KILL se srovnáním celého cíle.
- Vzdálené SSH tunely, zálohování, editor SQL a systémová služba jsou mimo zadání.

Vývojové vydání 0.1.0, revize balení 2, má všechny čtyři instalační balíčky,
kontrolní součty, metadata sestavení a zaznamenané testy instalace, provozu,
aktualizace, odstranění, SSH a tmux pro oba cílové systémy. Soubory jsou v
`dist/ubuntu-24.04` a `dist/almalinux-9.8`; strojový přehled je `dist/TEST-MATRIX.json`.
Etapy 1–4 se ještě jako celek nepovažují za plně ověřené: zbývá zejména kontrola
skutečných desktopových relací, vizuální shody, HiDPI a ručních databázových postupů
v obou UI. Kontejnerový Xvfb test tyto kontroly nenahrazuje.

</details>
