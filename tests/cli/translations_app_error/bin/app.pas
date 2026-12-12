program App;

uses
  System.SysUtils, Puy.Translations;

resourcestring
  SHello = 'Hello';

procedure Choose(const Language: string);
begin
  try
    TTranslations.DefaultLanguage := Language;
  except
    on E: ETranslationError do
      WriteLn(E.Message, ' [', E.FileName, ' ', E.Line, ' ', E.Column, ']');
  end;
  WriteLn('''', TTranslations.DefaultLanguage, ''': ', SHello);
end;

begin
  WriteLn(string.Join(',', TTranslations.Languages));
  Choose('fr');
  Choose('ja');
  // Chosen again, the file is parsed again
  Choose('fr');
end.
