program App;

uses
  System.SysUtils, Puy.Translations, Acme.Ui;

begin
  WriteLn(string.Join(',', TTranslations.Languages));
  WriteLn(TTranslations.IsAvailable('fr-CA'));
  TTranslations.DefaultLanguage := TTranslations.Negotiate('de, ja-JP;q=0.8');
  WriteLn(TTranslations.CurrentLanguage, ': ', SOk, ' / ', Files(2));
end.
