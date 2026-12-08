program TranslationsLookup;

// The messages a catalog gives (Puy.Translations README 4, 6): a resourcestring and TrN with
// and without a context, the original when there is no translation, a fuzzy or empty
// translation, an empty form of a plural (that form only falls back), and the plural forms the
// catalog's Plural-Forms chooses (Japanese: one form, Polish: three). Without a language, or with
// a language that has no translation, TrN gives Singular for 1 and Plural otherwise.

uses
  System.SysUtils, Puy.Translations;

resourcestring
  SSave = 'Save';
  SOpen = 'Open';
  SClose = 'Close';
  SQuit = 'Quit';
  SEmpty = '';

const
  Ja =
    'msgid ""'#10 +
    'msgstr ""'#10 +
    '"Language: ja\n"'#10 +
    '"Plural-Forms: nplurals=1; plural=0;\n"'#10 +
    #10 +
    'msgctxt "TranslationsLookup.SSave"'#10 +
    'msgid "Save"'#10 +
    'msgstr "保存"'#10 +
    #10 +
    '#, fuzzy'#10 +
    'msgctxt "TranslationsLookup.SOpen"'#10 +
    'msgid "Open"'#10 +
    'msgstr "開く"'#10 +
    #10 +
    'msgctxt "TranslationsLookup.SClose"'#10 +
    'msgid "Close"'#10 +
    'msgstr ""'#10 +
    #10 +
    '# Another original under the same name is another message'#10 +
    'msgctxt "TranslationsLookup.SQuit"'#10 +
    'msgid "Exit"'#10 +
    'msgstr "終了"'#10 +
    #10 +
    'msgid "%d file"'#10 +
    'msgid_plural "%d files"'#10 +
    'msgstr[0] "%d 個のファイル"'#10 +
    #10 +
    'msgctxt "menu"'#10 +
    'msgid "%d item"'#10 +
    'msgid_plural "%d items"'#10 +
    'msgstr[0] "%d 項目"'#10;

  Pl =
    'msgid ""'#10 +
    'msgstr ""'#10 +
    '"Plural-Forms: nplurals=3; plural=(n==1 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);\n"'#10 +
    #10 +
    'msgid "%d file"'#10 +
    'msgid_plural "%d files"'#10 +
    'msgstr[0] "%d plik"'#10 +
    'msgstr[1] "%d pliki"'#10 +
    'msgstr[2] "%d plików"'#10 +
    #10 +
    'msgid "%d dog"'#10 +
    'msgid_plural "%d dogs"'#10 +
    'msgstr[0] "%d pies"'#10 +
    'msgstr[1] ""'#10 +
    'msgstr[2] "%d psów"'#10;

procedure Show;
const
  Files: array[0..5] of Integer = (0, 1, 2, 5, 22, 112);
  Dogs: array[0..2] of Integer = (1, 3, 5);
  Items: array[0..1] of Integer = (1, 2);
begin
  WriteLn('[', TTranslations.CurrentLanguage, '] ', SSave, ' | ', SOpen, ' | ', SClose, ' | ',
    SQuit, ' | "', SEmpty, '"');
  for var N in Files do
    Write(' ', Format(TrN('%d file', '%d files', N), [N]));
  WriteLn;
  for var N in Dogs do
    Write(' ', Format(TrN('%d dog', '%d dogs', N), [N]));
  WriteLn;
  for var N in Items do
    Write(' ', Format(TrN('menu', '%d item', '%d items', N), [N]), ' / ',
      Format(TrN('%d item', '%d items', N), [N]), ' / ',
      Format(TrN('other', '%d item', '%d items', N), [N]));
  WriteLn;
end;

begin
  TTranslations.LoadText('ja', Ja);
  TTranslations.LoadText('pl', Pl);
  Show;
  TTranslations.DefaultLanguage := 'ja';
  Show;
  TTranslations.DefaultLanguage := 'pl';
  Show;
  TTranslations.DefaultLanguage := 'de';
  Show;
  TTranslations.DefaultLanguage := '';
  Show;
end.
