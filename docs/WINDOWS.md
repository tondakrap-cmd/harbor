# Harbor pro Windows x64

Harbor 0.8.0 obsahuje grafickou aplikaci, TUI s příkazy pro automatizaci, licence a tento návod. Server MariaDB se instaluje samostatně. Místní balíčky nejsou digitálně podepsané.

## První spuštění

1. Spusťte **harbor-0.8.0-windows-x64.msi**. Český průvodce instaluje klienty do `%LOCALAPPDATA%\Programs\Harbor` pro přihlášeného uživatele. V nabídce Start přibudou Harbor a Harbor TUI. Pro přenosné použití rozbalte celý ZIP do vlastní složky. Pro běžnou práci stačí účet bez práv správce.
2. Dvojklikem na **harbor.exe** otevřete grafickou aplikaci. V nabídce Připojení můžete otevřít demo bez serveru. Grafická verze vyžaduje funkční ovladač OpenGL.
3. Pro terminál otevřete ve složce programu PowerShell ve Windows Terminalu. Spusťte jeden z příkazů níže. V terminálovém rozhraní otevře F3 profily, F1 nápovědu a Ctrl+C program ukončí.

~~~powershell
.\harbor.exe --demo
.\harbor-tui.exe --demo
.\harbor-tui.exe --help
~~~

Demo používá ukázková data v paměti. Skutečné zálohy a obnovy vyžadují připojení k MariaDB.

## Připojení a soubory

V novém profilu vyplňte jméno, hostitele, port (obvykle 3306) a uživatele. TCP ve výchozím stavu ověřuje certifikát a identitu serveru. Použijte jméno uvedené v certifikátu, případně cestu k souboru CA ve formátu PEM. Pro první kontrolu zvolte účet s omezenými oprávněními a volbu **Jen pro čtení**. Profil uložte, otestujte a připojte se.

| Co hledáte | Kde |
| --- | --- |
| Profily a nastavení obou klientů | `%APPDATA%\harbor\settings.json` |
| Výchozí adresář záloh | `%LOCALAPPDATA%\harbor\backups` |
| Uložená hesla | Správce pověření Windows, obecná pověření |
| Výchozí exporty CSV | Domovská složka uživatele |

Zapamatování hesla je volitelné. Uložte profil s touto volbou a připojte se se zadaným heslem. Harbor ho uloží až po úspěšném přihlášení. Po změně cíle, účtu nebo TLS u profilu s uloženým heslem se změní ID profilu. Zadejte heslo znovu, zkontrolujte naplánované úlohy a v Připojení dokončete odstranění starého hesla.

Pro data používejte NTFS. Harbor u nových ZIPů, CSV a nastavení omezí přístup na aktuálního uživatele. Zálohu zveřejní až po ověření přes pevný odkaz ve stejné složce. Svazky bez podpory přístupových práv nebo pevných odkazů nejsou vhodné. ZIP se šifruje jen na výslovnou volbu, přičemž manifest s názvy databází zůstává čitelný.

**Starší zálohy** vytvořené před touto opravou mohou postrádat řádky tabulek sestavených pouze z generovaných sloupců. Pokud takové tabulky používáte, vytvořte ze zdroje novou zálohu a ověřte ji obnovou vedle originálu.

## Zálohování z PowerShellu

Následující příklad předpokládá uložený profil Test s dostupným heslem a databázi obchod. Pro automatizaci používejte konzolový program harbor-tui.exe. Příkaz backup zálohu vytvoří. Poslední příkaz pouze zkontroluje připravenost cíle bez zápisu.

~~~powershell
$dir = Join-Path $env:LOCALAPPDATA 'harbor\backups'
.\harbor-tui.exe backup --profile Test --databases obchod --dir $dir
if ($LASTEXITCODE -ne 0) { throw 'Záloha se nezdařila' }
.\harbor-tui.exe backups --dir $dir
# Doplňte skutečný název právě vytvořeného ZIPu z výpisu.
$zip = Join-Path $dir 'test-YYYYMMDD-HHMMSS.zip'
.\harbor-tui.exe inspect $zip --json
.\harbor-tui.exe verify $zip
.\harbor-tui.exe restore $zip --profile Test --database obchod --target obchod_kopie --dry-run
~~~

Skutečnou obnovu provádějte jen z důvěryhodného archivu. Bez volby `--dry-run` se začne zapisovat. Volba `--replace` bez `--dry-run` smaže existující cílovou databázi bez dalšího dotazu. Obnova není atomická.

Při použití `--password-file`, `HARBOR_PASSWORD_FILE` nebo `--encrypt-password-file` musí být soubor běžný text UTF-8 bez BOM, nejvýše 64 KiB. Vlastníkem musí být přihlášený uživatel a přístup smí mít jen on, SYSTEM a místní správci. Zkontrolujte ve vlastnostech souboru kartu Zabezpečení a upřesnění dědičnosti. Pro šifrování archivu použijte samostatné heslo s alespoň 8 znaky a uchovejte ho odděleně od archivu.

## Místní služba, konfigurace a protokoly

V **Připojení → Přístup k serveru** zvolte **lokálně** a vyplňte krátký název služby z Windows, obvykle `MariaDB`. V TUI zvolte `LOCAL` a `NONE`. Nastavení uložte a znovu se připojte. SQL používá TCP. Přístup k hostiteli je samostatný. Pro Linux můžete vybrat SSH s klíčem nebo agentem.

Na stránce **Služba a logy** uvidíte stav, PID, disk, události aplikací nebo soubor chyb. Harbor umí službu spustit, zastavit a restartovat pod aktuálním účtem. Při restartu počká Harbor na dokončení zastavování ve stavu `StopPending` až 15 minut. Po vypršení limitu zobrazí aktuální stav. Pokud se služba zastaví později, spusťte ji ručně. Při odmítnutí přístupu požádejte správce o oprávnění k dané službě. [Přístupová práva služeb Windows](https://learn.microsoft.com/en-us/windows/win32/services/service-security-and-access-rights)

Pro trvalé volby použijte zvláštní adresář, který už MariaDB zahrnuje přes `!includedir` v `my.ini`. Zadejte cestu do profilu. Harbor spravuje pouze `zz-harbor.cnf`, zálohuje předchozí verzi a provádí kontrolu formátu voleb. V systému Windows neprovádí ověření voleb spuštěním serverového programu. Před restartem ověřte, že služba soubor přečte a že volby vaše verze MariaDB podporuje. Pro protokoly použijte absolutní místní cesty s příponou .log, .err nebo .slow.

## Plánované zálohy

1. Uložte profil, připojte se, v Zálohách vyberte databáze a cílovou složku. Zkontrolujte ruční zálohu.
2. Otevřete **Plánované zálohy** nebo v TUI **Plán záloh – vytvořit**. Zadejte místní čas ve formátu HH:MM a počet záloh. Pro přihlášení použijte uložené pověření nebo soukromý soubor. Pro šifrování vyberte samostatný soukromý soubor.
3. Zkontrolujte náhled a potvrďte plán. Jeden denní plán na profil lze stejným postupem změnit a z klienta odebrat. Úloha má v názvu identifikátor profilu odvozený otiskem. Přístupové heslo se nepředává argumentem. Při změně uloženého cíle zastaví zálohu kontrola otisku připojení. Plán po změně obnovte.
4. Plánovač používá běžná práva přihlášeného uživatele. Při odhlášení nelze garantovat zálohu v určenou hodinu. Zkontrolujte historii v Plánovači a ověřte archiv. [Microsoft o kontextu spuštění úloh](https://learn.microsoft.com/en-us/windows/win32/taskschd/security-contexts-for-running-tasks)

Při změně přihlášení u profilu s uloženým heslem dostane profil nový identifikátor. Harbor nabídne odebrání původní úlohy. Zálohy zůstanou uložené. Pro změněný profil vytvořte nový plán. Pokud starou úlohu ponecháte, v seznamu ji poznáte podle označení **profil chybí**. U každé úlohy se zobrazuje i poslední výsledek z Plánovače (`LastTaskResult`).

Správa služby a plánovače vyžaduje Windows PowerShell 5.1 a dostupnost příslušných služeb. Před přemístěním přenosné verze nebo odinstalací odeberte plány odkazující na dosavadní cestu.

## Aktualizace a odebrání

V Nastavení zkontrolujte vydání. Pro instalaci vyžaduje Harbor odpovídající MSI a `SHA256SUMS` ze stejného vydání na GitHubu. Po potvrzení ověří kontrolní součet, název, verzi a identifikátor produktu a otevře Windows Installer. Zavřete oba klienty a dokončete průvodce. Samostatný proces počká na konec průvodce a odstraní dočasnou kopii MSI i po ukončení klienta. MSI instaluje oba klienty, včetně případu, kdy kontrolu zahájíte z přenosné kopie. Původní přenosné soubory zůstávají na místě. Přenosnou kopii aktualizujete rozbalením nového ZIPu.

Instalaci MSI odeberete přes Nastavení Windows → Aplikace. Profily, pověření a uživatelské zálohy zůstávají zachovány.

## Sestavení a kontrola

Ze zdrojů použijte rustup s Rustem 1.88.0 pro `x86_64-pc-windows-msvc`, MSVC Build Tools s podporou C++ a Windows SDK. Pro balení je potřeba Python 3.11 nebo vyšší a [WiX 3.14.1](https://github.com/wixtoolset/wix3/releases/tag/wix3141rtm). Rozbalte ověřený archiv wix314-binaries.zip do target\wix nebo nastavte WIX_BIN na adresář s candle.exe. Kontrolní součet a postup jsou ve [workflow](../.github/workflows/checks.yml).

~~~powershell
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
python scripts/package-windows.py
~~~

Výstupem je ZIP, MSI, jednotlivé součty .sha256 a společný SHA256SUMS v adresáři dist. Kontrolní součet lze spočítat pomocí `Get-FileHash -Algorithm SHA256` a porovnat s přiloženou hodnotou. Kontrolní součet nenahrazuje podpis vydavatele.

Volitelný test vyžaduje rozbalenou MariaDB pro Windows. Cestu k jejímu adresáři bin předejte příkazu níže. Test vytvoří a po skončení odstraní vlastní dočasný datový adresář, spustí server jen na místních adresách 127.0.0.1 a při testu monitoru též ::1 a před prvním zápisem zkontroluje jeho identitu podle adresáře dat. Testovací spojení nepoužívá TLS.

~~~powershell
python -X utf8 scripts/test-windows-db.py C:\test\mariadb-11.4.5-winx64\bin --monitor
~~~
