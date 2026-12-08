// puy-test: clock=0
program TranslationsDirectory;

// LoadDirectory registers each .po file of a directory under its name without the extension (in
// the order of their names; other files are skipped), and LoadFile without a language does the
// same for one file (Puy.Translations README 3). They read through the installed file system,
// here a TMemoryFileSystem, when the language is first chosen. A missing directory raises the
// exception of TDirectory.

uses
  System.SysUtils, System.IOUtils, Puy.Testing, Puy.Translations;

resourcestring
  SHello = 'Hello';

function Po(const Text: string): string;
begin
  Result := 'msgctxt "TranslationsDirectory.SHello"'#10'msgid "Hello"'#10'msgstr "' + Text + '"'#10;
end;

begin
  TFileSystem.Install(TMemoryFileSystem.Create);
  TDirectory.CreateDirectory('locales');
  TFile.WriteAllText('locales/pt_BR.po', Po('Olá'));
  TFile.WriteAllText('locales/ja.PO', Po('こんにちは'));
  TFile.WriteAllText('locales/messages.pot', Po('template'));
  TFile.WriteAllText('locales/README', 'not a catalog');
  TDirectory.CreateDirectory('extra');
  TFile.WriteAllText('extra/fi.po', Po('Hei'));
  TTranslations.LoadDirectory('locales');
  TTranslations.LoadFile('extra/fi.po');
  WriteLn(string.Join(',', TTranslations.Languages));
  var Tags: TArray<string> := ['pt-BR', 'ja', 'fi', 'messages'];
  for var Tag in Tags do
    TTranslations.WithLanguage(Tag, procedure begin WriteLn(Tag, ': ', SHello) end);
  try
    TTranslations.LoadDirectory('missing');
  except
    on E: Exception do
      WriteLn(E.ClassName);
  end;
end.
