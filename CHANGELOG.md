# Změny

## 0.8.0

- Linux s místním přístupem přes pkexec používá jedno ověření do odpojení nebo hodiny nečinnosti. Heslo správce se neukládá.
  Jiný proces stejného uživatele ověřenou relaci nepřevezme ani při `ptrace_scope=0`.
- Kontrola trvalé konfigurace serverem běží bez práv roota. Volby načítající knihovny,
  například `plugin_load_add`, Harbor odmítá.
- Přehled a detail spojení zahrnují vlastní monitor Harboru. Detail rozlišuje ID a adresu klienta, samostatně zobrazuje celkový a filtrovaný počet. Vlastní spojení nelze ukončit.
- Windows x64 přidává instalátor MSI, místní služby a události, trvalou konfiguraci, denní zálohy v Plánovači úloh a kontrolované předání aktualizace Windows Installeru.

- [Windows x64](docs/WINDOWS.md) má přenosný ZIP s desktopem a TUI,
  podporu Správce pověření a ochranu souborů pomocí oprávnění NTFS.
- Zálohy nyní zachovají řádky tabulek tvořených výhradně generovanými
  sloupci. Staré archivy takových tabulek vytvořte znovu ze zdroje.
  Chybu při čtení adresáře oba klienti i CLI ohlásí.
- Uložené heslo se použije pouze pro shodný účet, přenos, TLS a cestu CA.
  Změna těchto údajů u profilu se zapamatovaným heslem změní ID.
  Znovu zadejte heslo a vytvořte plán záloh pro nový profil.
- Desktop už nenabízí příliš široké vzorové pravidlo sudo.

- Desktop i TUI ukazují běžící verzi, porovnají ji s nejnovějším vydáním na
  GitHubu (koncepty se přeskočí) a při vyšší verzi nabídnou aktualizaci.
  Instalace použije podle platformy DEB, RPM nebo MSI a začne až po potvrzení.

## 0.7.0

- Desktop i TUI sdílejí přehled incidentů: závažnost, naměřené hodnoty, doporučený
  postup, omezení měření a přechod do diagnostiky. V simulaci lze vyřešit
  [čekání na zámek](docs/OPERATIONS.md#aplikace-čeká-na-zápis).
- Desktop: nová navigace a přehled, rychlý přechod na stránky a načtené
  položky (`Ctrl+K`), oddělený výběr a připojení profilu.
- [TUI](docs/TUI.md): vyhledávání akcí i bez diakritiky, živé filtry,
  klávesové zkratky pro diagnostiku a práce od velikosti 56 × 16.
- Zálohy: kontrola ZIP před zveřejněním a promazáním starších záloh,
  `inspect SOUBOR.zip [--json]`, kontrola archivu a cíle bez zápisu v obou
  rozhraních i přes `restore --dry-run`. CLI respektuje profil jen pro čtení
  i při obnově. Závěrečný `COMMIT` chrání poslední zápisy při `autocommit=0`.
  [Obnova s DDL není atomická](docs/OPERATIONS.md#kontrola-před-obnovou).
- `--keep` rozlišuje zdroje a výběry databází. Při změně rozsahu zálohy
  promazání pozastaví. Nové plány systemd kontrolují, zda se od naplánování
  nezměnilo uložené připojení. Starší plány je kvůli této kontrole nutné
  znovu nainstalovat.
- [Vývojová MariaDB](README.md#vývojová-mariadb-bez-tcp) s opakovatelným
  naplněním, soukromým socketem a samostatnou konfigurací.
- [Balíčky](docs/VALIDATION.md): společné určení verze a revize, kontrola
  rozbalených DEB v CI a zkouška upgradu ze syntetické revize 0.
- Opravy z review: nesoulad počtu řádků se odmítne před smazáním cíle, záloha
  neběží souběžně s obnovou, `--keep` ověřuje archivy v limitu a započte
  generované sloupce, TUI čeká na zápisy před ukončením. Výsledek testu
  spojení patří k poslednímu požadavku daného formuláře. Čekání na zámek
  metadat zůstane v diagnostice. Přírůstky čítačů se počítají jen ve stejném
  intervalu po resetu.

## 0.6.1

- Logo: značka „H“ ze dvou sloupků mola nad vlnou, vlevo nahoře v desktopu (v barvě
  motivu) i jako ikona okna a balíčků (packaging/harbor.svg). Dříve tam byl jen text
  „h harbor“, protože se z návrhu ztratil čtvereček značky.
- Uložené heslo, které se nepodařilo odstranit (zamčené nebo nedostupné úložiště, SSH),
  už nezmizí bez upozornění (#1): při vypnutí zapamatování zůstane volba zapnutá, aby
  šlo odstranění zopakovat; u smazaného profilu se heslo zapamatuje k pozdějšímu
  odstranění (desktop: Profily → Dokončit odstranění hesel, TUI: F10).
- Porovnání serverů: upozorní, když účet nevidí všechny účty a porovnání účtů tedy není
  úplné (#2); porovnává kolaci a výraz generovaných sloupců (#3), prefix a typ indexu
  (#4) a oprávnění k jednotlivým procedurám, funkcím a balíčkům (#5).
- scripts/test-keyring.sh bez HARBOR_TEST_HOST_DB_PORT nespouští databázovou část testu (#6).

## 0.6.0

- Porovnání dvou serverů: připojený server proti uloženému profilu; proměnné (bez těch,
  které se liší vždy: id, cesty, pozice GTID), účty a role po vlastnostech a oprávněních,
  schémata (databáze, tabulky, sloupce, indexy). Filtr podle oblasti, hledání, export CSV.
- Zapamatování hesla v systémovém úložišti (Secret Service: GNOME Keyring, KWallet),
  jen na požádání u uloženého profilu a jen po úspěšném přihlášení; nikdy do souboru.
  Bez úložiště (server, SSH) Harbor vysvětlí, že je třeba heslo zadat. Příkazová řádka
  použije uložené heslo, není-li zadán soubor s heslem. Zrušení volby nebo smazání
  profilu uložené heslo odstraní.
- Testy úložiště hesel v izolované relaci D-Bus (scripts/test-keyring.sh), porovnání
  instancí 10.11 a 11.4.
- CI: actions/checkout@v5.

## 0.5.0

- Aktivní spojení → Transakce a zámky: otevřené transakce InnoDB, čekání na zámky,
  kořenové blokující spojení, čekání na zámky metadat; ukončení celého spojení
  (KILL CONNECTION) s kontrolou, že číslo stále patří stejnému účtu.
- Výkon a dotazy: nejnáročnější tvary dotazů z performance_schema, z mysql.slow_log nebo
  ze souboru slow logu přes přístup k serveru; normalizace literálů, nejpomalejší vzorek,
  EXPLAIN vzorku v konzoli, zapnutí slow logu, vynulování statistik.
- Replikace: stav všech replikačních spojení (SHOW ALL SLAVES STATUS), start/stop,
  připojené repliky, GTID, Galera; binární logy s velikostí a mazáním starších
  (opsat název; Harbor upozorní, pokud server log ponechal, protože ho čte replika).
- SQL konzole: jeden příkaz na vlastním spojení; čtení v transakci READ ONLY s limitem
  1000 řádků a 60 s, zrušení, chybové zprávy serveru, historie, export do CSV (0600);
  zápisové příkazy jen po potvrzení.
- Profil „jen pro čtení“: zakáže změny, obnovy, akce služby, zápis konfigurace a zápisy v konzoli.
- Doktor: zastavená nebo zpožděná replika, stav uzlu Galera, flow control.
- Testy proti skutečnému páru primár/replika (scripts/test-replication.sh).
- TUI: obrazovky Výkon, Replikace a Konzole (klávesy [ a ]), záhlaví se posouvá.

## 0.4.0

- Přístup k serveru v profilu: lokálně nebo přes SSH (jen klíče/agent, BatchMode),
  práva správce přes sudo bez hesla nebo pkexec (lokálně). Návrh pravidla sudoers v aplikaci.
- Nová obrazovka Služba a logy: stav systemd jednotky, PID, doba běhu, spuštění po startu,
  obsazení disku s daty; spuštění, restart a zastavení (zastavení vyžaduje opsat název);
  journal nebo error log s filtrem a úrovní.
- Trvalá konfigurace: Harbor zapisuje jen vlastní soubor `zz-harbor.cnf` (skupina [mariadb])
  v adresáři konfigurace; před zápisem ho ověří binárkou serveru nanečisto, předchozí verzi
  uloží jako .bak. Proměnnou lze uložit do konfigurace přímo z obrazovky Proměnné.
- Ověřeno i proti MariaDB 10.5 (AlmaLinux 9) včetně restartu a projevení uložené hodnoty.
- TUI: obrazovka Služba (7), klávesa 0 pro Nastavení, dlouhé formuláře se posouvají.

## 0.3.0

- Zálohy do ZIP vlastním dumpem v Rustu (konzistentní snímek InnoDB, SHA-256 manifest,
  volitelné šifrování AES-256, práva 0600), obnova do nové nebo nahrazované databáze,
  ověření archivu. Archiv obnoví i klient `mariadb`.
- Úlohy na pozadí s vlastním spojením, průběhem a zrušením.
- Příkazová řádka `backup`, `restore`, `verify`, `backups` v obou programech; hesla jen
  ze souborů s právy 600; retence `--keep`.
- Plánované zálohy jako uživatelské časovače systemd s náhledem jednotek.
- Nová obrazovka Zálohy v desktopu i TUI (TUI: klávesy 1–9).
- Desktop: jednotné rozložení „seznam vlevo, detail vpravo“ s posuvným oddělovačem,
  pevným panelem filtrů a akcí nahoře a akcemi vybrané položky v záhlaví detailu;
  tabulky s pevnou hlavičkou a vlastním posuvníkem; velké formuláře v oknech;
  jednotná velikost písma tlačítek, polí i řádků; čitelný výběr řádku v motivu Original.
- TUI: nabídka F10 začíná akcemi aktuální obrazovky.

## 0.2.0

- Databáze: velikosti dat/indexů/nevyužitého místa, seznam tabulek s upozorněními,
  struktura tabulky (sloupce, indexy, cizí klíče, DDL), údržba ANALYZE/CHECK/OPTIMIZE/REPAIR,
  smazání databáze s opsáním názvu.
- Uživatelé: oprávnění na úrovni serveru, databáze a tabulky (zaškrtávání, provádí se jen
  rozdíl), šablony, role, výchozí role, zámek účtu, vypršení hesla, požadavek TLS, limity,
  smazání účtu/role.
- Nová obrazovka Proměnné: všechny systémové proměnné s původem a popisem klíčových
  parametrů, změna přes SET GLOBAL s kontrolou typu a rozsahu.
- Nová obrazovka Doktor: kontrola bezpečnosti, výkonu a údržby podle pravidel.
- Potvrzení každé změny ukazuje přesné SQL; desktop i TUI mají stejné funkce.
- TUI: klávesy 1–8 pro obrazovky, nabídka s akcemi seskupenými podle objektu.
- Desktop: čitelná navigace v bočním panelu tématu Original.

## 0.1.0

- První verze: přehled serveru, databáze, účty, aktivní spojení, profily, motivy,
  balíčky DEB a RPM.
