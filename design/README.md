# Harbor — návrh správce MariaDB

Tato složka zachycuje původní návrhy ve FigCraftu. Popis níže se týká
prototypu, ne rozsahu [implementovaného Harboru 0.6.1](../README.md).
Pět obrazovek a ukázková data nejsou snímky běžící aplikace.
Viz také [čtyři varianty](variants/README.md) a [původní předání](DESIGN_HANDOFF.md).

Na rozdíl od souborů FigCraft a PNG se [themes.json](themes.json) a
[tui-themes.json](tui-themes.json) vkládají při sestavení do
[harbor-themes](../crates/harbor-themes/src/lib.rs). Desktop používá písma
Liberation Sans, Serif a Mono místo návrhových Inter a Merriweather.

## Otevření

Otevřete `harbor-mariadb.figcraft` ve FigCraftu.
V panelu Prototype spusťte tok **Harbor · správa MariaDB**.
Levá navigace přepíná čtyři hlavní obrazovky. Přidat připojení otevírá
pátou obrazovku; Připojit vede zpět na přehled. Zobrazit spojení vede
na aktivní spojení. Ostatní ovládací prvky jsou vizuální návrhy, včetně
vyhledávání, formulářových polí, vytvoření databáze a ukončení dotazu.

## Obrazovky

1. Přehled serveru — metriky, provoz, instance, upozornění.
2. Databáze — přehled velikostí, tabulek a kolací.
3. Uživatelé a oprávnění — účet a hostitel, kontext přístupů.
4. Aktivní spojení — seznam procesů a náhled vybraného SQL.
5. Nové připojení — hostitel, port, účet a TLS.

## Východiska původního návrhu

- Správa přes databázový protokol je oddělena od správy služby v OS.
- Provozní graf předpokládá vlastní periodický sběr metrik.
- Údaje o operačním systému nejsou zaručeným výstupem MariaDB protokolu.
- Dlouhé dotazy závisí na oprávněních k zobrazení procesů.
- Změny oprávnění a ukončení dotazů mají vlastní potvrzovací krok.
- Pro ověření na Ubuntu a AlmaLinux rozhodují [testy aplikace a balíčků](../docs/VALIDATION.md), nikoli prototyp.

## Reprodukce

Generátor vytváří nativní vrstvy a prototypové odkazy pomocí FigCraft CLI.
Nejde o obrázky vložené do plátna. Náhledy jsou v `previews/`.

```powershell
python design/build_design.py
& 'C:\Program Files\ArtCraft\FigCraft\figcraft-cli.exe' run design/harbor.commands.json --out design/harbor-mariadb.figcraft
& 'C:\Program Files\ArtCraft\FigCraft\figcraft-cli.exe' export design/harbor-mariadb.figcraft -o design/previews --format png
```
