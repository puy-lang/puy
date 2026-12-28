// puy-test: test-fs, os=windows, clock=42
program DirectoryScopeWindows;

// The names that TDirectoryScope refuses on Windows, whichever file system is in use: drives and
// streams, what Windows shortens, devices.

uses
  System.SysUtils, System.IOUtils, Puy.Paths, Puy.Testing;

begin
  TFileSystem.Install(TMemoryFileSystem.Create('/work'));
  TDirectory.CreateDirectory('/work/sub');
  TFile.CreateSymLink('/work/device', 'sub/NUL');
  TFile.CreateSymLink('/work/drive', 'C:\x');
  for var Links in [TScopeLinks.InsideOnly, TScopeLinks.FollowOutside] do
  begin
    var S := TDirectoryScope.Create('.', Links);
    for var Name in ['sub\a.txt', 'C:a', 'C:\a', '\a', 'a.txt:stream', 'a.', 'sub\a ', 'NUL', 'nul.txt',
        'Com1', 'COM0', 'COM²', 'conin$', 'console', 'sub\..\..\x', 'sub/.\b'] do
      try
        S.WriteAllText(Name, '');
        WriteLn(Name, ': done');
      except
        on E: EInOutError do
          WriteLn(E.ErrorKind, ' ', E.Message);
      end;
  end;
  var S := TDirectoryScope.Create('.');
  for var Name in ['device', 'drive'] do
    try
      S.ReadAllText(Name);
    except
      on E: EInOutError do
        WriteLn(E.Message);
    end;
end.
