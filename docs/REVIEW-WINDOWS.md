# Review Harboru a ověření verze pro Windows

> Historický výchozí stav před sestavením 0.8.0. Následující údaje o ručním
> plánování, aktualizaci a místních službách popisují první Windows ZIP.
> Aktuální stav uvádějí [návod k verzi 0.8.0](WINDOWS.md) a [ověření](VALIDATION.md).


Výchozí stav je [main na revizi 82bfca3](https://github.com/tondakrap-cmd/harbor/tree/82bfca3), po vydání 0.7.0. Kontrola zahrnovala společné jádro, návaznost na desktop a TUI, testy, distribuci a izolovanou MariaDB. Zjištění seřazená podle dopadu uvádějí, co bylo pozorováno za běhu a co vyplývá ze čtení kódu.

**Před nasazením** vytvořte čerstvou zálohu, pokud máte tabulky tvořené jen generovanými sloupci. Po změně uloženého cíle či účtu zkontrolujte heslo a úlohy používající staré ID profilu. Pokud jste nasadili původní ukázku pravidel sudo, nechte ji zkontrolovat správcem hostitele.

## Opravená zjištění

### 1. Vysoká závažnost – ztráta řádků při zdánlivě úspěšné záloze

**Důkaz z MariaDB 11.4.5.** Ve zdroji byly dvě tabulky, každá se dvěma řádky. Druhá měla jediný sloupec `g INT AS (7) VIRTUAL`. Původní [dump_rows](../crates/harbor-core/src/backup.rs#L949) po odfiltrování generovaných sloupců vrátil nulu. Tuto hodnotu převzal manifest. Ověření archivu i obnova byly úspěšné, ale druhá tabulka po obnově neměla žádné řádky.

| Kontrola | Před opravou | Po opravě |
| --- | ---: | ---: |
| Řádků ve zdroji celkem | 4 | 4 |
| Řádků v manifestu | 2 | 4 |
| Řádků po obnově druhé tabulky | 0 | 2 |
| Součet generovaných hodnot po obnově | NULL | 14 |

Při záloze teď každý řádek takové tabulky vytvoří prázdnou n-tici `()`. Obnova nechá MariaDB dopočítat sloupce podle definice tabulky. Zcela chybějící metadata sloupců zastaví zálohu. [Integrační test](../scripts/test-windows-db.py) kontroluje počet i hodnoty po obnově. Starší neúplný archiv neobsahuje údaj, podle kterého by šlo chybějící řádky zpětně určit.

### 2. Vysoká závažnost – heslo mohlo přejít k jinému připojení

**Zjištěno kontrolou toku dat.** Desktop i TUI umějí zkoušet připojení z rozpracovaného formuláře. Změna adresy zachovala ID a původní [výběr hesla](../crates/harbor-core/src/secrets.rs#L58) rozlišoval uložené účty jen podle ID. Formulář tak mohl při prázdném poli použít původní heslo pro jiný účet či server. Po úspěšném přihlášení s ručně zadaným heslem mohl [pracovník](../crates/harbor-core/src/worker.rs#L422) přepsat údaj původního profilu. Nebyl prokázán skutečný únik přihlašovacích údajů.

Kontrola před čtením i zápisem teď používá aktuálně uložený profil. Porovnává přenos včetně hostitele a portu, uživatele, režim TLS a cestu CA. Pouhé přejmenování účtu v seznamu profilů zachová ID. Při změně přihlášení u profilu se zapamatovaným heslem přidělí [upsert_profile](../crates/harbor-core/src/config.rs#L97) nové ID a staré heslo oddělí. Pokud zůstalo zapamatování zapnuté, staré ID čeká na dokončení odstranění. Zastaralý formulář už smazané ID neobnoví. Změny kryje test `credentials_follow_renames_but_never_a_different_login`.

### 3. Vysoká závažnost při použití ukázky sudo – nepřiměřeně široká oprávnění

Původní [nastavení hostitele](../crates/harbor-desktop/src/ui.rs#L1138) doporučovalo seznam administrativních programů bez omezení argumentů. Takové pravidlo přesahovalo vybranou službu a konfigurační soubor. Desktop už tuto ukázku nenabízí a vysvětluje potřebu omezit přesné operace. Harbor nemění existující pravidla na hostitelích. Přístup k hostiteli je ve výchozím stavu vypnutý a pro samotnou práci s SQL není potřeba.

### 4. Střední závažnost – nečitelný adresář vypadal jako prázdný

Původní výpis při chybě čtení vrátil prázdný seznam. CLI tak mohlo hlásit úspěch a žádné zálohy i při chybné cestě. Obě UI a CLI dnes používají [try_list_backups](../crates/harbor-core/src/backup.rs#L1733). Chyby výpisu se předávají uživateli. Chybějící dosud nevytvořená složka se stále považuje za prázdnou. Test odlišuje chybějící cestu, běžný soubor, adresář s příponou .zip a platný archiv s příponou .ZIP.

### 5. Blokující pro Windows – platformní závislosti a zápis souborů

Původní sestavení skončilo v jádře na 15 chybách. Vedle importů Unixu vyžadovala změnu i synchronizace adresářů po zápisu, umístění profilů a výběr systémového úložiště hesel.

- [Souborová vrstva](../crates/harbor-core/src/files.rs) vytváří soukromé soubory výhradně a kontroluje oprávnění na otevřeném souboru. Dočasný soubor nastavení má vlastní jméno, před přejmenováním se uzavře. Linux zachovává režim 0600 a synchronizaci adresáře.
- [Windows testy](../crates/harbor-core/tests/windows.rs) kontrolují nepovolený přístup k souboru s heslem, dostupné režimy připojení a samostatně práci s dočasným záznamem ve Správci pověření.
- Sestavení používá stejnou knihovnu SQLx a stejné operace v obou UI. Instalace DEB a RPM se ve Windows nenabízí. Podrobnosti o ruční aktualizaci a Plánovači úloh jsou v [návodu](WINDOWS.md).

## Co zůstává otevřené

| Priorita | Místo a dopad | Doporučené ověření nebo změna |
| --- | --- | --- |
| Vysoká pro provoz | [Obnova s nahrazením](../crates/harbor-core/src/backup.rs#L1375) smaže cíl před vytvořením databáze a přehráním SQL. Chyba oprávnění, definice objektu nebo výpadek mohou zanechat neúplný cíl. | Nejprve ověřit obnovu do nové databáze, včetně pohledů, událostí a explicitních odkazů na původní schéma. Kontrola `--dry-run` SQL nepřehrává. |
| Střední | [Instalace aktualizace na Linuxu](../crates/harbor-core/src/update.rs#L464) kontroluje SHA-256 jen při přítomnosti `SHA256SUMS`. [Výběr vydání](../crates/harbor-core/src/update.rs#L99) bere první vyhovující položku a nezohledňuje příznak předběžného vydání s čistě číselným tagem. | Před dalším distribuovaným vydáním určit pravidla pro předběžná vydání a ověřování původu balíčků. Otestovat chybějící součty a předběžnou verzi před stabilní. Windows ZIP je zatím nepodepsaný. |
| Střední | [Příkazy hostitele](../crates/harbor-core/src/host.rs#L172) zapisují vstup před zahájením měření limitu a čtou výstupy do paměti bez pevné horní meze. Deklarovaných 120 s nepokrývá případ zablokovaného vstupu. | Přidat test s pomalým procesem, měřit čas od spuštění a omezit objem výstupu. Zjištění je ze čtení kódu, v tomto běhu se zablokování nereprodukovalo. |
| Střední | Ručně vytvořená úloha Windows při výběru podle názvu nemá kontrolu otisku profilu jako [časovač systemd](../crates/harbor-core/src/schedule/systemd.rs). | Při změně připojení ověřit uložený cíl úlohy. Další verze může exportovat definici pro Plánovač úloh včetně otisku. |

Při další práci má smysl držet pravidla připojení, obnovy a kontroly přístupů v jádře. [Session a Worker](../crates/harbor-core/src/worker.rs) už oddělují generace připojení a po obnově čekají na nový snímek. Testy pokrývají opožděné odpovědi po přepnutí serveru, odmítnutí zápisu při zastaralých datech i blokování další obnovy. Oba rozsáhlé soubory UI ale stále obsahují vlastní logiku ukládání a zapomínání hesel. Příští změnu tohoto postupu je vhodné sjednotit v jádře.

## Ověření této pracovní kopie

| Prostředí | Výsledek |
| --- | --- |
| Windows x64, Rust 1.88.0 MSVC | 182 úspěšných, 0 neúspěšných, 9 standardně vynechaných testů. Formátování a Clippy s `-D warnings` prošly. |
| Správce pověření Windows | Samostatně prošel jeden z vynechaných testů. Vytvořil unikátní dočasný záznam, ověřil české znaky, záznam odstranil a znovu zkontroloval jeho nepřítomnost. |
| Ubuntu 24.04 pod WSL2, Rust 1.88.0 | 188 úspěšných, 0 neúspěšných, 17 vynechaných testů. Prošly Clippy, sestavení i šest kontrol PTY včetně ukončení signálem a změny rozměrů. |
| Desktop a terminál na Windows | Vykreslení debug prohlídky v demu, vizuální kontrola přehledu a připojení, spuštění a ukončení rozbaleného desktopu, interaktivní TUI a ukončení Ctrl+C. |
| MariaDB 11.4.5 pro Windows | Izolovaná instance na 127.0.0.1 bez TLS. Šifrovaný ZIP, seznam, manifest, odmítnutí ověření bez hesla, ověření s heslem, zkouška bez zápisu, obnova do další databáze, porovnání textu, BLOB, NULL a generovaných řádků, blokace nahrazení přes profil jen pro čtení. |
| Distribuce | [Balicí skript](../scripts/package-windows.py) zkontroloval oba klienty po rozbalení ZIPu. Ověřen SHA-256 hotového souboru. Lokální sestavení zachovává číslo 0.7.0 z Cargo. |

Testy nebyly provedeny proti uživatelským databázím. Zbývají živé zkoušky vlastního CA a ověření identity přes TLS, správy přes SSH, replikace, Galery, skutečné aktualizace a linuxových instalačních balíčků. Nová úloha GitHub Actions je připravená ve zdrojích, vzdálený běh ani vydání se neprovedly.
