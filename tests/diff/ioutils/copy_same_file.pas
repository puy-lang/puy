// puy-test: test-fs, skip-web
program CopySameFile;

// TFile.Copy of a file onto itself is an EInOutError that keeps the contents, with Overwrite too
// (spec/stdlib/System.IOUtils/TFile.md 3).

uses
  System.SysUtils, System.IOUtils;

procedure TryCopy(const Source, Dest: string; Overwrite: Boolean);
begin
  try
    TFile.Copy(Source, Dest, Overwrite);
    WriteLn('copied');
  except
    on E: Exception do WriteLn(E.ClassName);
  end;
  WriteLn(TFile.ReadAllText(Source));
end;

begin
  TFile.WriteAllText('m7242_same.txt', 'contents');
  TryCopy('m7242_same.txt', 'm7242_same.txt', False);
  TryCopy('m7242_same.txt', 'm7242_same.txt', True);
  TFile.Delete('m7242_same.txt');
end.
