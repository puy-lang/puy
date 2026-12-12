program App;

uses
  System.SysUtils, Puy.Translations, Acme.Ui;

resourcestring
  SHello = 'Hello';

procedure Show;
begin
  WriteLn(TTranslations.CurrentLanguage, ': ', SHello, ' / ', SOk, ' / ', SCancel, ' / ',
    Files(3), ' / ', Format(TrN('%d file', '%d files', 3), [3]));
end;

begin
  // The application's layer only: `fr` is the library's alone
  WriteLn(string.Join(',', TTranslations.Languages));
  WriteLn(TTranslations.IsAvailable('fr'));
  WriteLn(TTranslations.Negotiate('fr, ja;q=0.5'));
  Show;
  TTranslations.DefaultLanguage := 'ja';
  Show;
  // The library's `fr` is used for its strings even though the application has no `fr`
  TTranslations.WithLanguage('fr', Show);
  // The library's `de` cannot be parsed: W0043 once, and its strings keep the original texts
  TTranslations.WithLanguage('de', Show);
  TTranslations.WithLanguage('de', Show);
  // A registration of the program replaces the one of `[translations]`
  TTranslations.LoadText('ja', 'msgctxt "App.SHello"' + #10 + 'msgid "Hello"' + #10 +
    'msgstr "やあ"');
  TTranslations.DefaultLanguage := 'ja';
  Show;
end.
