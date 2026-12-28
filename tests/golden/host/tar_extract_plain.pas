// puy-test: test-fs, os=windows, clock=1781000000000000000
program TarExtractPlain;

// Extracting where files have no permissions (the runner's file system, with the names of
// Windows; spec/stdlib/Puy.Tar/README.md 5): the options do nothing for the permissions, and
// the names that Windows takes for something else are refused. There are no links either: a hard
// link is a copy, and counts for the limit.
uses
  Puy.Tar,
  System.Classes,
  System.IOUtils,
  System.SysUtils;

procedure Extract(const Name: string);
begin
  var S := TBytesStream.Create;
  var W := TTarWriter.Create(S);
  W.Add(TEncoding.UTF8.GetBytes('content'), Name);
  W.Close;
  S.Position := 0;
  try
    TTarReader.Create(S).ExtractAll('out', [TTarExtractOption.AllPermissions]);
    WriteLn(Name, ': ok');
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  Extract('file');
  Extract('file');
  Extract('App::Cpan.3');
  Extract('C:/x');
  Extract('..\x');
  Extract('dir./x');
  Extract('dir /x');
  Extract('dir/nul.txt');
  Extract('com1');
  Extract('CONOUT$.x');
  Extract('com');
  var Name := 'out/file';
  WriteLn(TFile.ReadAllText(Name), ' ', TFile.GetInfo(Name).HasPermissions);
  for var Limit in [0, 14, 13] do
  begin
    var S := TBytesStream.Create;
    var W := TTarWriter.Create(S);
    W.Add(TEncoding.UTF8.GetBytes('content'), 'first');
    var E := Default(TTarEntry);
    E.Kind := TTarEntryKind.HardLink;
    E.Name := 'second';
    E.LinkTarget := 'first';
    W.AddEntry(E);
    W.Close;
    S.Position := 0;
    var R := TTarReader.Create(S);
    R.MaxTotalSize := Limit;
    try
      R.ExtractAll('out');
      TFile.WriteAllText('out/second', 'changed');
      WriteLn(TFile.ReadAllText('out/first'), ' ', TFile.ReadAllText('out/second'));
    except
      on Failure: ETarError do
        WriteLn(Failure.Message);
    end;
  end;
end.
