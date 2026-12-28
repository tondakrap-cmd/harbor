# Architektura Harboru (0.8.0)

Platformní rozdíly popisuje [Harbor pro Windows](WINDOWS.md). Přístupová práva
souborů jsou soustředěna ve [files.rs](../crates/harbor-core/src/files.rs).
Linux používá režim 0600, Windows chráněný seznam oprávnění DACL při vytvoření
a kontrolu vlastníka a přístupu přes otevřený soubor. Linuxové časovače
jsou v [schedule/systemd.rs](../crates/harbor-core/src/schedule/systemd.rs).

Desktop a TUI jsou samostatné procesy nad stejnou knihovnou. Nepotřebují
webový server, vlastní službu Harboru ani společný proces na pozadí. Volitelná
správa **existující služby MariaDB** je oddělená od databázového spojení.

## Kde hledat kód

| Část [workspace](../Cargo.toml) | Odpovědnost |
| --- | --- |
| [harbor-desktop](../crates/harbor-desktop/src/main.rs) → `harbor` | egui/eframe, [obrazovky a dialogy](../crates/harbor-desktop/src/ui.rs), nativní okno a ikona |
| [harbor-tui](../crates/harbor-tui/src/main.rs) → `harbor-tui` | Ratatui/Crossterm, obsluha terminálu, [navigace a formuláře](../crates/harbor-tui/src/ui.rs) |
| [harbor-core](../crates/harbor-core/src/lib.rs) | model, relace, MariaDB, simulace, správa hostitele, zálohy, CLI a kontrola vydání; bez závislosti na UI |
| [harbor-themes](../crates/harbor-themes/src/lib.rs) | společné identifikátory motivů a palety; převod na barvy a komponenty provádí každý klient |

Oba vstupní body nejprve předají argumenty [CLI](../crates/harbor-core/src/cli.rs).
`backup`, `restore`, `inspect`, `verify` a `backups` proto nevyžadují grafickou relaci ani TTY.
V interaktivním režimu má každé UI vlastní stav výběru, filtrů, formulářů
a potvrzení. Stav připojení a načtená data drží `Session` v daném procesu.

## Od akce uživatele k výsledku

1. UI předá [relaci](../crates/harbor-core/src/worker.rs) typovanou `Operation`.
   `Worker` zpracovává požadavky v samostatném vlákně s Tokio. Zprávy obsahují
   číslo generace připojení. Při změně serveru se rozpracované čtení ruší;
   `poll` zahodí odpovědi předchozích generací.
2. [Backend](../crates/harbor-core/src/backend.rs) používá SQLx s ovladačem MySQL
   a rustls. Po připojení kontroluje MariaDB. Monitorovací pool má maximálně
   **jedno spojení**, nejde o limit pro celý proces. `Backend::demo()` používá
   stejný datový model, ale vrací ukázky v paměti. Chyba spojení demo neaktivuje.
3. U obsazeného pracovníka může `Session` odložit čtení. Novější požadavek
   stejného druhu nahrazuje starší. Zápisy `Apply`, spuštění úloh, konzole
   a porovnání do této fronty nejdou. Během `Apply` pracovník odmítne přepnutí
   serveru i odpojení.
4. `Session::tick` přebírá `Response` nebo chybu, hlídá cíl detailu, obnovuje
   snímek a po změně znovu načítá otevřené detaily. Výchozí interval obnovy
   je 5 s. Pracovník má limit 15 s, pro Doktora 60 s a pro údržbu tabulek
   30 minut. Jde o limity operací pracovníka, ne celé životnosti úloh na pozadí.
   Po timeoutu zápisu nelze předpokládat, že server změnu neprovedl.

### Měření

Snímek čte stav, databáze, účty a procesy podle oprávnění. Při nedostupnosti
`mysql.user` uvede omezení a zkusí `CURRENT_USER()`. Vlastní monitorovací
spojení je v seznamu označené podle `CONNECTION_ID()`. Před ukončením spojení backend
monitor vždy vyloučí z výběru. Stejné jméno účtu ani IP adresu nepoužívá jako identifikátor. Přehled počtů tabulek a součtů
`DATA_LENGTH + INDEX_LENGTH` používá mezipaměť s výchozím intervalem 60 s.
To není měření volného místa na disku.

Pro QPS odečte backend od globálního `Questions` hodnotu `Questions` vlastní
relace. [Rate::sample](../crates/harbor-core/src/model.rs) dělí rozdíl dvou
takto upravených hodnot monotónním časem. Při změně ID spojení, poklesu uptime
nebo čítače se rychlost nevypočte a historie začíná znovu. Graf obsahuje
nejvýše 120 naměřených rychlostí. Dotazy jiných spojení včetně dalších úloh
Harboru se započítávají.

### Provozní události

`Backend::snapshot_with_triage` doplní snímek o globální čítače, dostupné
vazby zámků InnoDB (nejvýše 128), nejstarší transakci a údaje o replikaci
a Galeře. [Pravidla](../crates/harbor-core/src/triage.rs) sestaví `Triage`:
nálezy podle závažnosti, podklady, další krok, cíl navigace a omezení měření.
Nález neobsahuje tělo SQL. Číslo relace slouží k navigaci, nikoli jako
ověřený cíl zásahu. Detailní diagnostika se načítá na vyžádání.

- Aktivní jsou viditelné relace `Query` a `Execute` včetně čekajících, bez
  monitoru. `Threads_running` je globální a zahrnuje i monitor. Počet současných
  dotazů od 30 s se liší od přírůstku `Slow_queries` za minutu.
- Pro přírůstky jsou potřeba srovnatelné vzorky stejného spojení. První měření,
  restart, vynulování čítačů nebo příliš krátký odstup mohou výpočet znemožnit.
- `Session::triage` poskytuje přehled pro aktuální generaci spojení. Chybějící
  nebo zastaralé podklady neznamenají nulový provoz. Harbor nevede trvalou
  historii incidentů ani automaticky nespouští nápravu.

Stejné nálezy zpracuje [desktopový přehled](../crates/harbor-desktop/src/ui/overview.rs)
a [přehled TUI](../crates/harbor-tui/src/ui/cockpit.rs). Každý klient má vlastní
[navigaci v desktopu](../crates/harbor-desktop/src/ui/workspace.rs) nebo
[ovládání terminálu](../crates/harbor-tui/src/ui/workbench.rs).

## Změny, diagnostika a úlohy

- [Model](../crates/harbor-core/src/model.rs) popisuje řízené změny jako `Change`.
  [admin.rs](../crates/harbor-core/src/admin.rs) obsahuje mimo jiné pravidla
  oprávnění a hodnot proměnných. [sql.rs](../crates/harbor-core/src/sql.rs)
  připravuje SQL a náhled bez přihlašovacích tajemství. Potvrzení zobrazuje UI;
  `Backend::apply` před provedením znovu kontroluje například cíl `KILL QUERY`.
  Kontrola cíle a příkaz nejsou jedna atomická operace.
- [diagnostics.rs](../crates/harbor-core/src/diagnostics.rs) zpracovává zámky,
  výkon, replikaci i klasifikaci příkazu konzole. [console.rs](../crates/harbor-core/src/console.rs)
  spouští jeden příkaz na vlastním spojení. Čtení používá `READ ONLY`, výsledek
  má nejvýše 1 000 řádků. Příkazům začínajícím `SELECT` či `WITH` přidává
  `max_statement_time=60`. Zrušení se pokusí provést `KILL QUERY` dalším spojením.
- [compare.rs](../crates/harbor-core/src/compare.rs) samostatně načte oba servery,
  porovná proměnné, účty s oprávněními a schéma a vrátí rozdíly i upozornění na
  neúplné výsledky. Neporovnává obsah řádků.
- [backup.rs](../crates/harbor-core/src/backup.rs) spouští úlohy `JobSpec`
  s průběhem a možností zrušení. Záloha a obnova mají vlastní spojení, ověření
  je lokální. ZIP obsahuje SQL soubory a nešifrovaný `manifest.json` formátu
  `harbor-backup` verze 1. `inspect` čte jen manifest. Před vytvořením pevného
  odkazu s výsledným názvem proběhne `verify` nad dočasným souborem. SHA-256
  kontroluje obsah položek, ne důvěryhodnost zdroje.
- Volitelná položka `retention` rozšiřuje formát 1 o otisky profilu, zdroje,
  výběru a rozsahu objektů. CLI ji po dokončení zálohy používá při `--keep`.
  Úlohy z UI ani spojení bez dostupného `server_uid` ji nepřidávají.
  [Omezení retence](OPERATIONS.md#kdy-se-staré-zálohy-nemažou) nebrání čtení starších archivů.
- `JobSpec::Preflight` i `Restore` ověří vybranou položku a podmínky na cílovém
  serveru. Jen `Restore` pokračuje vytvořením databáze a provedením příkazů;
  při nahrazení nejprve provede `DROP DATABASE`. Závěrečný `COMMIT` potvrdí
  i poslední zápisy při `autocommit=0`, nezajistí však atomickou obnovu s DDL.
- [schedule.rs](../crates/harbor-core/src/schedule.rs) generuje uživatelské
  jednotky systemd a úlohy Plánovače Windows. Oba systémy spouštějí
  `backup --profile-id …` na stroji klienta s otiskem uloženého připojení
  (`--profile-pin`). Při neshodě CLI zálohu nespustí. Nejde o správu systémové
  služby MariaDB.
- [host.rs](../crates/harbor-core/src/host.rs) má samostatný `HostWorker` pro
  systemd, disk, logy a `zz-harbor.cnf`. Profil může přístup vypnout (výchozí),
  spouštět příkazy lokálně nebo přes `ssh` v režimu `BatchMode=yes`. Zvýšení
  oprávnění je volitelné (`sudo -n`, lokálně i `pkexec`). SSH netuneluje SQL.
  Na Linuxu drží worker po ověření jeden [pomocný proces](../crates/harbor-core/src/host/admin.rs)
  s pevnou službou, režimem zápisu a adresářem. Klient vytvoří propojenou dvojici
  [bezejmenných unixových socketů](https://doc.rust-lang.org/std/os/unix/net/struct.UnixStream.html#method.pair).
  Jeden konec předá pomocníkovi na standardním vstupu a výstupu. Pomocník odmítne
  běžné roury a přijímá pouze typované požadavky. Před otevřením relace klient vypne
  příznak [`PR_SET_DUMPABLE`](https://man7.org/linux/man-pages/man2/pr_set_dumpable.2const.html).
  Jiný proces stejného uživatele pak nemůže socket převzít ani při `ptrace_scope=0`.
  Když to nejde, relace se neotevře. Klient čte diagnostiku odděleně
  a zobrazí nejvýše 300 znaků z prvního neprázdného řádku.
  Konec vstupu nebo hodina bez správcovského požadavku proces ukončí.
  Po výpadku komunikace se nedokončené zápisy automaticky neopakují.
  Kontrola voleb serverem běží bez zvýšení oprávnění. Při UID 0 spouští Harbor
  všechny kroky kontroly přes `setpriv` pod UID a GID 65534 bez doplňkových skupin.
  Když snížení oprávnění selže, Harbor konfiguraci neuloží.
  Na Windows používá klient Windows PowerShell bez profilu a předává data přes standardní vstup v JSON.
  Formulářová data se nevkládají do zdrojového kódu skriptů.

## Profily, oprávnění a tajemství

[ConfigStore](../crates/harbor-core/src/config.rs) načte `harbor/settings.json`
na Windows pod `%APPDATA%`, na Linuxu pod absolutním `$XDG_CONFIG_HOME`, jinak pod `~/.config`. Při změně zamkne
`settings.lock`, přečte aktuální stav a zapíše dočasný soubor, který po synchronizaci
atomicky přejmenuje. `Settings` a `Profile` zachovávají neznámá pole. Starší
profily bez ID získají při načtení stabilní identifikátor odvozený z názvu.

Výchozí nový profil používá `harbor@localhost:3306`, TCP s `VerifyIdentity`
a bez zapamatování hesla. Alternativou je výslovné testovací TCP bez TLS
nebo na Linuxu Unix socket s absolutní cestou. Heslo není polem profilu. [Secret Service](../crates/harbor-core/src/secrets.rs)
na Linuxu a Správce pověření na Windows používají ID uloženého profilu.
Před použitím nebo uložením hesla se kontroluje uložené připojení. Změna účtu,
přenosu, režimu TLS nebo cesty CA u zapamatovaného připojení přidělí nové ID. Zadané heslo má přednost před uloženým;
pracovník ho ukládá až po úspěšném přihlášení. `pending_password_removals`
obsahuje stará ID po odebrání nebo změně připojení, u kterých čeká odstranění hesla.

Příznak `read_only` je výchozně vypnutý. `Session` v UI blokuje `Apply`, obnovu,
zápisy konzole, ovládání služby a zápis konfigurace. Obnovu blokuje i společný
`start_job`, tedy také při spuštění z CLI. Kontrola bez zápisu zůstává
dostupná. Vynucení oprávnění musí zajistit server a operační systém.
Podrobnosti o heslech, souborech a obnově jsou v [provozní příručce](OPERATIONS.md).

## Vzhled a testy

`harbor-themes` vkládá [desktopové](../design/themes.json) a [terminálové](../design/tui-themes.json)
palety pomocí `include_str!`. Změna palety vyžaduje nové sestavení. Desktop používá
Liberation Sans, Serif a Mono ([licence](../crates/harbor-desktop/assets/FONT-LICENSE.txt)),
ne písma pojmenovaná v grafické předloze. FigCraft a PNG jsou návrhové podklady,
ne součást vykreslování. TUI má navíc výchozí motiv Turbo Classic.

Testy jsou u modulů, v [harbor-core/tests](../crates/harbor-core/tests/),
[desktopovém UI](../crates/harbor-desktop/src/ui/tests.rs) a [TUI](../crates/harbor-tui/src/ui/tests.rs).
Viz [postup kontrol a omezení balení](VALIDATION.md) a [ovládání terminálu](TUI.md).
