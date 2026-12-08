program TranslationsIsolates;

// A new isolate starts with the translations registered and the default language of the isolate
// that started it, not with the language of the starting task's WithLanguage (Puy.Translations
// README 5). Afterwards each isolate has its own: a language registered or chosen in one is not
// seen by the other.

uses
  System.SysUtils, Puy.Isolates, Puy.Translations;

resourcestring
  SHello = 'Hello';

function Entry: string;
begin
  Result := SHello + ' [' + TTranslations.CurrentLanguage + '] ' +
    string.Join(',', TTranslations.Languages);
  TTranslations.LoadText('it', 'msgctxt "TranslationsIsolates.SHello"'#10'msgid "Hello"'#10'msgstr "Ciao"'#10);
  TTranslations.DefaultLanguage := 'it';
  Result := Result + ' -> ' + SHello;
end;

begin
  TTranslations.LoadText('fr', 'msgctxt "TranslationsIsolates.SHello"'#10'msgid "Hello"'#10'msgstr "Bonjour"'#10);
  TTranslations.LoadText('de', 'msgctxt "TranslationsIsolates.SHello"'#10'msgid "Hello"'#10'msgstr "Hallo"'#10);
  TTranslations.DefaultLanguage := 'fr';
  TTranslations.WithLanguage('de',
    procedure
    begin
      WriteLn(SHello, ' / child: ', TIsolate.Run<string>(Entry).Value);
    end);
  WriteLn(SHello, ' [', TTranslations.CurrentLanguage, '] ', string.Join(',', TTranslations.Languages));
end.
