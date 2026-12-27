# Harbor

Správce MariaDB v Rustu: desktop `harbor` (egui/eframe) a samostatný terminálový
`harbor-tui` (Ratatui/Crossterm). Oba mají 14 obrazovek nad společným jádrem.
Pro první vyzkoušení bez serveru spusťte `harbor --demo` nebo `harbor-tui --demo`.

**Harbor 0.8.0** zahrnuje místní správu MariaDB na Windows, jednu ověřenou relaci
pro místní Linux a detail spojení včetně vlastního monitoru.

[Harbor ve službě](docs/OPERATIONS.md): bezpečné připojení, hledání blokující
transakce, záloha, kontrola cíle před obnovou a postup při havárii.

V repozitáři: [ovládání TUI](docs/TUI.md) · [architektura](docs/ARCHITECTURE.md) ·
[kontroly a balení](docs/VALIDATION.md) · [změny verzí](CHANGELOG.md).
[Původní zadání](PROJECT_BRIEF.md) a [přenosový manifest](TRANSFER_MANIFEST.json)
popisují historické předání návrhů, ne obsah aktuální verze.

## Windows x64

[Instalace, zálohy a sestavení MSI a ZIPu](docs/WINDOWS.md).
Instalátor přidá do nabídky Start **Harbor** a **Harbor TUI** pro aktuálního uživatele.
Z přenosného ZIPu spusťte po rozbalení **harbor.exe** nebo v PowerShellu
`.\harbor-tui.exe --demo`. Oba klienti podporují MariaDB přes TCP, Správce pověření,
zálohy na NTFS, Plánovač úloh, místní službu Windows a správu Linuxu přes SSH.

## Spuštění ze zdrojů

Linuxové cíle balení jsou Ubuntu 24.04 LTS a AlmaLinux 9, x86_64. V kořeni repozitáře
`rustup` vybere Rust 1.88.0 podle [rust-toolchain.toml](rust-toolchain.toml).
Potřebujete také C překladač a linker. Na stroji bez grafiky stačí sestavit TUI:

```bash
cargo run --locked -p harbor-tui -- --demo
```

Pro sestavení včetně desktopu připravte i knihovny X11/Wayland, xkbcommon, EGL a OpenGL.
Na Ubuntu 24.04 například:

```bash
sudo apt install build-essential pkg-config libx11-dev libxcursor-dev libxrandr-dev \
  libxi-dev libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev libegl1-mesa-dev libgl1-mesa-dev
cargo build --locked --workspace
cargo run --locked -p harbor-desktop -- --demo
```

Desktop vyžaduje grafickou relaci. Knihovnu `libxkbcommon-x11` načítá za běhu;
závislosti uvádějí [DEB control](packaging/deb/harbor.control) a [RPM spec](packaging/rpm/harbor.spec).
TUI vyžaduje interaktivní UTF-8 terminál, nikoli grafické prostředí.

### Tři možnosti připojení

1. **Vestavěná simulace `--demo`** pracuje se smyšlenými daty v paměti.
   Nejde o skutečnou databázi: počty v přehledu nemusí odpovídat detailům, konzole
   neprovádí zápisy a nelze vytvořit ani obnovit zálohu serveru. Demo simuluje
   i některé změny, například vytvoření DB, práci s účty, ukončení spojení,
   ovládání repliky a mazání binlogů. Po odpojení se změny simulace ztratí.
2. **Lokální vývojová MariaDB** níže je skutečný server s ukázkovými daty.
3. **Vlastní testovací server** nastavte v desktopu v *Připojení* nebo v TUI
   přes `F3` → `n`. Zadejte název, uživatele a hostitele s portem
   nebo absolutní cestu k Unix socketu. Uložení, test spojení a připojení jsou
   samostatné akce. Bez `--demo` se interaktivní klient sám nepřipojí a chybu
   skutečného spojení nikdy nenahradí simulací.

TCP ve výchozím nastavení ověřuje TLS certifikát i identitu serveru
(`VerifyIdentity`, volitelně vlastní CA v PEM). Nešifrované TCP vyžaduje
výslovnou testovací volbu. Lokální Unix socket TLS nepoužívá.

### Vývojová MariaDB bez TCP

Na Ubuntu 24.04 použijte MariaDB 10.11. Po instalaci nástrojů spusťte
[skript](scripts/dev-db.sh) z kořene repozitáře jako běžný uživatel
(nikoli `root` ani `harbor_dev`). Skript používá také `flock` z `util-linux`.

```bash
sudo apt install mariadb-server-core mariadb-client-core tmux python3
bash scripts/dev-db.sh start
bash scripts/dev-db.sh status
```

`start` spustí vlastní `mariadbd` v tmux a zahrnuje opakovatelné naplnění
[ukázkovými daty](scripts/dev-db.sql). Nemění systémovou službu. Server je dostupný
jen přes soukromý socket `$PWD/.test-data/dev-db/mariadb.sock`, neposlouchá na TCP.
Účet `harbor_dev` má **jen v této izolované instanci** prázdné heslo. Má plná
práva k `harbor_demo` a smí číst sloupce `User`, `Host`, `plugin` z `mysql.user`.
`status` ověří instanci a vypíše verzi a počty řádků; při zastaveném serveru
skončí s nenulovým kódem.

Skript vytvoří `.test-data/dev-db/config/harbor/settings.json`, pokud ještě
neexistuje. Existující nastavení nepřepíše. Přednastavený adresář záloh v UI
je `.test-data/dev-db/backups` (pro CLI zadejte `--dir`).
Spusťte jeden z klientů s oddělenou konfigurací **bez `--demo`**:

```bash
XDG_CONFIG_HOME="$PWD/.test-data/dev-db/config" cargo run --locked -p harbor-tui
XDG_CONFIG_HOME="$PWD/.test-data/dev-db/config" cargo run --locked -p harbor-desktop
```

Vyberte **Harbor Demo** (TUI: `F3`, výběr profilu, `Enter`; desktop:
*Připojení*), zvolte *Připojit* a v *Databázích* otevřete `harbor_demo`.
V SQL konzoli můžete vyzkoušet `SELECT * FROM harbor_demo.order_summary LIMIT 5`.
Změny se ukládají do `.test-data/dev-db/data`. Volitelný `seed` za běhu doplní
chybějící ukázky, nepřepisuje upravené řádky a nemaže vlastní data. Po práci se
odpojte; `stop` ukončí vývojovou instanci a zachová data pro příští `start`.

```bash
bash scripts/dev-db.sh seed
bash scripts/dev-db.sh stop
```

### Vzhled a ovládání

Desktop nabízí Original (výchozí), Terra, Clarity a Nocturne. Terminál přidává
výchozí Turbo Classic. Změna motivu nemění spojení ani formuláře. Desktop používá
přibalená otevřená písma Liberation Sans/Serif/Mono, včetně licence; Terra má patkové
nadpisy. Fonty jsou náhradou za Inter/Merriweather z referencí. FigCraft není
potřeba při sestavení ani při běhu.

- **Desktop:** `Ctrl+K` nebo `F1` otevře rychlý přechod na stránky, profily
  a již načtené objekty. `Ctrl+F` vybere filtr seznamu, `F3` otevře *Připojení*,
  `F5` obnoví data stránky. `Ctrl+Enter` v *Připojení* naváže spojení a v konzoli
  spustí příkaz. Přehled zkratek najdete v *Nastavení*.
- **[Terminál](docs/TUI.md):** `:` nebo `F10` otevře nabídku s hledáním,
  `F1` nápovědu, `F3` profily. Minimální velikost je 56 × 16. Před ukončením
  přes `Ctrl+C` vyčkejte na dokončení úloh na *Zálohách* (`8`).

## Data a změny

Na Windows viz [umístění souborů a hesel](docs/WINDOWS.md#připojení-a-soubory).
Na Linuxu oba klienti používají `$XDG_CONFIG_HOME/harbor/settings.json`, jinak
`~/.config/harbor/settings.json`. Sdílejí profily a interval obnovy (výchozí 5 s);
motiv má každý vlastní. Přihlašovací heslo v profilu není. Volitelné zapamatování
vyžaduje uložený profil, úspěšné přihlášení a dostupné systémové úložiště Secret
Service (např. GNOME Keyring). V SSH relaci může být nutné zadat heslo ručně.
Pokud odebrání hesla selže, odemkněte úložiště a znovu vypněte zapamatování.
U již smazaného profilu zvolte *Dokončit odstranění hesel* v Připojení nebo přes F10.

Pro pouhé prohlížení použijte účet s omezenými právy a zapněte *Jen pro čtení*
(výchozí stav nového profilu je vypnuto). V obou UI tato volba blokuje řízené
změny, obnovu, zápisy v konzoli, ovládání služby a zápis konfigurace. Nenahrazuje
oprávnění MariaDB ani systému. Také CLI odmítne obnovu přes tento profil,
ale dovolí kontrolu bez zápisu (`--dry-run`).

Přehled ukazuje provozní události se závažností, naměřenými údaji, doporučeným
krokem a přechodem do detailu. Uvádí i mezery v měření. V `--demo` si můžete
vyzkoušet [vyhledání blokující relace](docs/OPERATIONS.md#aplikace-čeká-na-zápis).

QPS se počítá ze změny čítače `Questions` za skutečně uplynulý čas. Od globální
hodnoty se odečítají dotazy vlastní monitorovací relace, ne dalších spojení.
Detail **Spojení** ukazuje počet spojení na serveru i počet zobrazených řádků.
Monitorovací relaci označuje slovem **Harbor** podle ID spojení, nezobrazuje
její interní dotaz a nedovolí ji ukončit. Další klienti stejného účtu zůstávají
samostatně s adresou a portem. Při aktivním filtru, omezených oprávněních
nebo změně mezi vzorky se může počet viditelných řádků lišit od celkového.

První vzorek nemá rychlost; restart, reset čítače či nové spojení začínají nový úsek.
Graf drží nejvýše 120 vzorků. Počty tabulek a velikosti v přehledu se běžně měří
nejvýše jednou za 60 s. Velikosti a počty řádků jsou odhady z `information_schema`.
Při chybě obnovy mohou být zobrazená data neaktuální. Viditelnost závisí na právech.

### Správa (od verze 0.2)

- **Databáze:** velikost dat, indexů a nevyužitého místa; tabulky s enginem, odhadem
  řádků, kolací a upozorněními (bez primárního klíče, MyISAM, jiná kolace, fragmentace);
  počty pohledů, procedur, triggerů a událostí. Detail tabulky: sloupce, indexy, cizí
  klíče a `SHOW CREATE`. Údržba ANALYZE / CHECK / OPTIMIZE / REPAIR s výstupem serveru.
  Vytvoření a smazání databáze (systémové databáze smazat nelze).
- **Uživatelé a oprávnění:** oprávnění na úrovni serveru, databáze a tabulky jako
  zaškrtávací seznam (jen platná oprávnění dané úrovně, GRANT OPTION); Harbor provede
  jen rozdíl proti současnému stavu. Granty se zástupnými znaky (`shop_db.*` bez
  escapování) se zobrazují jako vzor a upravují beze změny. Šablony: jen čtení,
  aplikační, zálohovací a monitorovací účet. Role MariaDB (vytvoření, přidělení,
  výchozí role), zámek účtu, vypršení hesla, požadavek TLS a limity v jednom
  `ALTER USER`. Sloupcová oprávnění se zobrazují. Harbor odmítne smazat nebo zamknout
  účet, kterým je připojen.
- **Proměnné:** všechny systémové proměnné s původem (výchozí, konfigurace, změněno za
  běhu), výchozí hodnotou, rozsahem a popisem; přes 30 klíčových parametrů s českým
  vysvětlením. `SET GLOBAL` s kontrolou typu a rozsahu (velikosti s příponou K/M/G)
  a s ověřením, že se vlastnosti proměnné na serveru mezitím nezměnily. Změna platí do
  restartu serveru. Trvalý zápis přes *Uložit do konfigurace* vyžaduje přístup k hostiteli.
- **Doktor:** kontrola podle pravidel bez zápisu: anonymní účty, účty bez hesla,
  vzdálený root, využití spojení, neúspěšná připojení, buffer pool, dočasné tabulky na
  disku, tabulky bez PK a MyISAM, fragmentace, binlogy bez expirace, slow log, dlouhé
  transakce, TLS. Kontroly, na které účet nemá právo, uvede jako neprovedené.

### Zálohy (od verze 0.3)

- **Záloha do ZIP** vlastním logickým dumpem v Rustu přes SQL spojení: funguje i vzdáleně
  a nepotřebuje `mariadb-dump`. Tabulky InnoDB se čtou v jednom konzistentním snímku,
  netransakční (MyISAM, Aria) jsou v manifestu označené. Archiv obsahuje jeden SQL soubor
  na databázi (tabulky, data, pohledy, procedury, funkce, triggery, události, sekvence)
  a `manifest.json` s kontrolními součty SHA-256. Binární data jsou v hexadecimálním zápisu,
  hodnoty generovaných sloupců se neukládají. Volitelné AES-256 šifruje SQL soubory,
  **nikoli manifest**. Archiv vzniká s právy 0600 pod dočasným názvem `.part`
  a před zveřejněním a promazáním starších archivů se ověří.
- **Obnova** do nové databáze (kopie vedle originálu) nebo nahrazení existující
  (v UI vyžaduje opsat název). Před obnovou se ověří kontrolní součet vybrané položky.
  Nahrazení nejprve smaže původní databázi. Obnova není atomická; chyba nebo zrušení
  může zanechat neúplná data. Obnovujte jen archivy z důvěryhodného zdroje.
- **Ověření** archivu: kontrolní součty a rozdělení SQL na příkazy bez připojení
  k serveru. Neověřuje původ archivu ani nenahrazuje zkušební obnovu.
- Zálohy a obnovy běží na pozadí s vlastním spojením, ukazují průběh a lze je zrušit;
  sledování serveru mezitím pokračuje.
- **Plánované zálohy** používají uživatelský časovač systemd v
  `$XDG_CONFIG_HOME/systemd/user`, jinak `~/.config/systemd/user`.
  [Starší plány znovu nainstalujte](docs/OPERATIONS.md#plánované-zálohy),
  aby kontrolovaly otisk připojení (`--profile-pin`). Pro běh bez
  přihlášení musí být aktivní uživatelský správce systemd (např. přes *linger*).

`harbor` i `harbor-tui` podporují `backup`, `backups`, `inspect SOUBOR.zip [--json]`,
`verify` a `restore` bez okna a bez TTY. Viz [příklady, hesla a retence](docs/OPERATIONS.md#záloha-na-konci-směny)
a [kontrola cíle přes `restore --dry-run`](docs/OPERATIONS.md#kontrola-před-obnovou).
CLI s `--replace` bez `--dry-run` se před smazáním cíle neptá.

### Služba, logy a konfigurace (od verze 0.4)

Přístup k hostiteli je ve výchozím stavu vypnutý a je nezávislý na SQL spojení.
V profilu ho lze nastavit lokálně (Harbor běží na stejném stroji) nebo
přes **SSH** (`uživatel@hostitel`, přihlášení klíčem nebo agentem; SSH běží v dávkovém režimu
a nevytváří tunel pro SQL). Zkontrolujte cíl a název služby. Příkazy běží s právy
daného uživatele, volitelně přes `sudo -n` nebo lokálně přes `pkexec`.

Na AlmaLinuxu zvolte v **Připojení → Přístup k serveru** možnost **lokálně**
a **pkexec**, profil uložte a připojte se znovu. V TUI odpovídají volby
`LOCAL` a `PKEXEC`. První správcovský požadavek spustí ověření přes
[polkit](https://polkit.pages.freedesktop.org/polkit/pkexec.1.html).
Harbor poté posílá požadavky stejnému procesu. Relace končí odpojením,
změnou připojení, ukončením klienta nebo po **60 minutách bez správcovského
požadavku**. Běžné dotazy SQL a kontrola stavu služby lhůtu neprodlužují.
Stránka **Proměnné** čte `zz-harbor.cnf` s běžnými právy. Pokud soubor
chybí nebo je čitelný, obejde se bez ověření a správcovskou relaci neprodlouží.
Harbor neukládá systémové heslo. Ověření instalace aktualizací, přístupu ke
klíčence, přihlášení do MariaDB a přístup přes SSH jsou samostatné.

- **Služba a logy:** stav jednotky systemd, PID, doba běhu, obsazení disku s daty;
  spuštění, restart, zastavení (opsat název služby); journal nebo error log s filtrem.
- **Trvalá konfigurace:** Harbor spravuje jen vlastní soubor `zz-harbor.cnf` ve skupině
  `[mariadb]` (`/etc/my.cnf.d` na AlmaLinux, `/etc/mysql/mariadb.conf.d` na Ubuntu).
  Volby načítající knihovny, například `plugin_load_add`, Harbor odmítá.
  Pokud najde binárku serveru, vyzkouší nový soubor bez práv roota přes
  `--defaults-file=… --help --verbose`. Pro kontrolu z účtu root je potřeba
  `/usr/bin/setpriv` z projektu util-linux.
  Předchozí verzi uloží jako `zz-harbor.cnf.harbor-<čas>.bak`. Změny se projeví
  po restartu, pokud server načítá zvolený adresář.

### Diagnostika (od verze 0.5)

- **Transakce a zámky** (Aktivní spojení): kdo koho blokuje, kořenové blokující spojení,
  nečinné relace s otevřenou transakcí, čekání na zámky metadat; ukončení dotazu nebo
  celého spojení.
- **Výkon a dotazy:** nejnáročnější dotazy podle celkového času z `performance_schema`,
  tabulky `mysql.slow_log` nebo souboru slow logu (přes přístup k serveru).
- **Replikace:** repliky a jejich chyby, start/stop, Galera, binární logy a jejich mazání.
- **SQL konzole:** jeden příkaz na samostatném spojení, čtení v transakci
  `READ ONLY` (nejvýše 1 000 řádků, pro `SELECT` a `WITH` limit 60 s),
  zápis po potvrzení, historie a export CSV. Do vlastního SQL nevkládejte hesla.

### Porovnání serverů (od verze 0.6)

Připojený server lze porovnat s jiným uloženým profilem: proměnné (bez těch, které se
liší vždy), účty a role včetně oprávnění a schémata (databáze, tabulky, sloupce, indexy).
Výsledek je seznam rozdílů „jen vlevo / jen vpravo / liší se“ s hodnotami vedle sebe
a exportem do CSV. Verze 0.6.1 upozorní na omezený seznam účtů a zohlední také
kolace a výrazy generovaných sloupců, prefixy a typy indexů i oprávnění k rutinám.
Nejde o porovnání datových řádků ani automatickou synchronizaci.

### Verze a aktualizace

V *Nastavení* desktopu i TUI je běžící verze. Kontrola stáhne nejnovější vydání
z [GitHub Releases](https://github.com/tondakrap-cmd/harbor/releases) a koncepty
přeskočí. Pokud vydání obsahuje novější odpovídající balíček, Harbor nabídne
aktualizaci. Linux používá DEB nebo RPM. Windows vyžadují MSI pro x64
a soubor SHA256SUMS ze stejného vydání. Instalace začne až po potvrzení.
Ve Windows dokončete instalaci v průvodci a spouštějte novou verzi z nabídky Start.
Původní přenosný ZIP zůstane beze změny.

### Před potvrzením změny

U řízených databázových změn v UI zkontrolujte server, cíl a náhled SQL.
Při správě účtů se v náhledu skrývají hesla i jejich hashe. Změna hesla podporuje
jen samostatný `mysql_native_password`. Smazání databáze, účtu nebo role vyžaduje
opsat název. `KILL QUERY` znovu porovná údaje o cíli a ukončuje dotaz podle
`QUERY_ID`; kontrola a ukončení nejsou atomické. Po výpadku spojení nebo timeoutu
nejprve ověřte výsledek na serveru, teprve pak případně opakujte zápis.

## Kontroly a balíčky

`cargo test --locked --workspace` vynechá integrace s externími službami. `scripts/test-instances.sh`
používá oddělené kontejnery MariaDB 10.5, 10.11 a 11.4 bez TCP; nejde o vývojovou
instanci výše. Testy mění data, nepoužívejte je na vlastním serveru.

`scripts/package.sh` sestavuje offline samostatné balíčky `harbor` a `harbor-tui`:
DEB jen na Ubuntu 24.04, RPM jen na AlmaLinux 9. Neinstalují MariaDB ani službu
a nemění firewall nebo SELinux. [Postup, výsledky a omezení](docs/VALIDATION.md)
rozlišují sestavení, kontrolu rozbaleného DEB bez instalace, testy instalace
v kontejnerech a upgrade ze syntetické revize.
