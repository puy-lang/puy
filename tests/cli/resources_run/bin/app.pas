// Puy.Resources under `puy run` reads the files `resources` names from the disk
// (docs/spec/build.md 5.3): wildcards leave out names that start with `.` and the files under
// `src/`, a file on the disk that no pattern names is not found (with why), names match in case
// on every file system, full names start with the package's name, and the file system is
// read-only.
program App;

uses System.SysUtils, System.Classes, Puy.Resources;

procedure Fails(const Name: string);
begin
  try
    TResources.ReadAllBytes(Name);
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  Write(TResources.ReadAllText('templates/page.html'));
  WriteLn(Length(TResources.ReadAllBytes('static/site.css')));
  for var Name in TResources.List do
    WriteLn('  ', Name);
  for var Name in TResources.List('@acme/app/templates') do
    WriteLn('  ', Name);
  WriteLn(TResources.Exists('templates/sub/a.txt'), ' ', TResources.Exists('templates/sub'),
    ' ', TResources.Exists('templates/.hidden'));
  Fails('other.txt');
  Fails('static/site.js');
  Fails('src/inside.md');
  Fails('Templates/page.html');
  Fails('templates/Page.html');
  Fails('@acme/other/a.txt');
  Fails('templates/../other.txt');
  Fails('/templates/page.html');
  Fails('templates\page.html');
  Fails('');

  var Stream := TResources.OpenRead('templates/sub/a.txt');
  WriteLn(Stream.Size);

  var FS := TResources.FileSystem;
  for var Entry in FS.ListDirectory('templates') do
    WriteLn(Entry.Name, ' ', Entry.Kind = TFileKind.fkDirectory);
  WriteLn(FS.Canonicalize('templates/sub/../page.html'));
  var Handle := FS.OpenFile('templates/page.html', TFileOpenMode.omRead);
  WriteLn(Handle.Seek(-2, TFileSeekOrigin.fsoEnd), ' ', Length(Handle.Read(10)));
  try
    Handle.Seek(-1, TFileSeekOrigin.fsoBeginning);
  except
    on E: EInOutError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteLn(FS.GetInfo('templates', True).Kind = TFileKind.fkDirectory, ' ',
    FS.GetInfo('static/site.css', True).Size);
  try
    FS.RemoveFile('templates/page.html');
  except
    on E: EInOutError do
      WriteLn(E.ClassName, ' ', E.ErrorKind = TIOErrorKind.ekPermissionDenied, ': ', E.Message);
  end;
end.
