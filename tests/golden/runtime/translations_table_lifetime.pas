program TranslationsTableLifetime;

// Removing a catalog's table can shift the index cached by another choice. A saved choice
// still reads its own catalog after a nested scope, and previously read strings stay alive.

uses Puy.Translations;

resourcestring
  SHello = 'Hello';

const
  Prefix = 'msgctxt "TranslationsTableLifetime.SHello"'#10'msgid "Hello"'#10;

begin
  TTranslations.LoadText('fr', Prefix + 'msgstr "old French"'#10);
  TTranslations.LoadText('de', Prefix + 'msgstr "old German"'#10);
  TTranslations.LoadText('it', Prefix + 'msgstr "Italian"'#10);
  TTranslations.DefaultLanguage := 'fr';
  var Kept := SHello;

  TTranslations.WithLanguage('de',
    procedure
    begin
      WriteLn(SHello);
      TTranslations.LoadText('fr', Prefix + 'msgstr "new French"'#10);
      TTranslations.DefaultLanguage := 'fr';
      WriteLn(SHello);
      TTranslations.WithLanguage('it',
        procedure
        begin
          TTranslations.LoadText('de', Prefix + 'msgstr "new German"'#10);
          WriteLn(SHello);
        end);
      WriteLn(SHello);
    end);

  WriteLn(SHello);
  WriteLn(Kept);
end.
