// puy-test: clock=0
program TranslationsErrors;

// When ETranslationError is raised (Puy.Translations README 3): LoadText parses at once;
// LoadFile and LoadDirectory only register, and the file is read and parsed when its language
// is first chosen (assigning DefaultLanguage, entering WithLanguage), which raises then and
// leaves the language as it was. A file that cannot be read (missing, not UTF-8) gives Line and
// Column 0. An empty language is an argument error. Reading a
// resourcestring and TrN never raise. The files are in a TMemoryFileSystem.

uses
  System.SysUtils, System.IOUtils, Puy.Testing, Puy.Translations;

resourcestring
  SHello = 'Hello';

procedure Report(const What: string; const Action: TProc);
begin
  try
    Action();
    WriteLn(What, ': ok');
  except
    on E: ETranslationError do
      WriteLn(What, ': ', E.ClassName, ' "', E.Message, '" file="', E.FileName, '" ', E.Line,
        ':', E.Column);
    on E: Exception do
      WriteLn(What, ': ', E.ClassName, ' "', E.Message, '"');
  end;
end;

begin
  TFileSystem.Install(TMemoryFileSystem.Create);
  TFile.WriteAllText('bad.po', 'msgid "a"'#10'msgstr "b'#10);
  var Latin1: TBytes := [$6D, $73, $67, $69, $64, $20, $22, $E9, $22];
  TFile.WriteAllBytes('latin1.po', Latin1);
  TFile.WriteAllText('good.po', 'msgctxt "TranslationsErrors.SHello"'#10'msgid "Hello"'#10'msgstr "Hej"'#10);

  Report('LoadText', procedure begin TTranslations.LoadText('xx', 'msgid "a"'#10'oops'#10) end);
  WriteLn('registered: ', string.Join(',', TTranslations.Languages));
  Report('LoadFile bad', procedure begin TTranslations.LoadFile('bad.po', 'sv') end);
  Report('LoadFile missing', procedure begin TTranslations.LoadFile('missing.po') end);
  Report('LoadFile latin1', procedure begin TTranslations.LoadFile('latin1.po') end);
  WriteLn('registered: ', string.Join(',', TTranslations.Languages));
  Report('default sv', procedure begin TTranslations.DefaultLanguage := 'sv' end);
  WriteLn('default: "', TTranslations.DefaultLanguage, '" ', SHello);
  Report('with missing', procedure begin TTranslations.WithLanguage('missing', procedure begin WriteLn('not run') end) end);
  Report('with latin1', procedure begin TTranslations.WithLanguage('latin1', procedure begin WriteLn('not run') end) end);
  Report('replace sv', procedure begin TTranslations.LoadFile('good.po', 'sv') end);
  Report('default sv', procedure begin TTranslations.DefaultLanguage := 'sv-SE' end);
  WriteLn('default: "', TTranslations.DefaultLanguage, '" ', SHello, ' ', TrN('a', 'b', 2));
  Report('LoadText empty', procedure begin TTranslations.LoadText('', '') end);
end.
