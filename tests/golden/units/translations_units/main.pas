program Main;

// The resourcestrings of a unit and of the program are looked up by their full names
// (Unit.SName, the program's name for the program's), compared ignoring case: the catalog's
// contexts are written in another case. The same original under another context is a different
// message.

uses
  Puy.Translations, Greetings;

resourcestring
  SHello = 'Hello';

const
  Catalog =
    'msgctxt "GREETINGS.shello"'#10 +
    'msgid "Hello"'#10 +
    'msgstr "Bonjour (unit)"'#10 +
    #10 +
    'msgctxt "greetings.SBye"'#10 +
    'msgid "Bye"'#10 +
    'msgstr "Au revoir"'#10 +
    #10 +
    'msgctxt "main.SHello"'#10 +
    'msgid "Hello"'#10 +
    'msgstr "Bonjour (program)"'#10;

begin
  TTranslations.LoadText('fr', Catalog);
  WriteLn(Greetings.SHello, ' / ', Bye, ' / ', SHello);
  TTranslations.DefaultLanguage := 'fr';
  WriteLn(Greetings.SHello, ' / ', Bye, ' / ', SHello);
end.
