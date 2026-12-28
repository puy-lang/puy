// puy-test: test-fs, clock=42
program CopyOntoItself;

// Copying a file onto itself is an error that keeps the contents, by another spelling of the path
// and through links too: on the host's file system of this test (which has no links) and on
// TMemoryFileSystem. The file system of an OS is in crates/puy-cli/tests/file_links.rs.

uses
  System.SysUtils, System.IOUtils, Puy.Testing;

procedure TryCopy(const Source, Dest: string);
begin
  try
    TFile.Copy(Source, Dest, True);
    WriteLn('copied');
  except
    on E: EInOutError do
      WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
  WriteLn('  ', TFile.ReadAllText(Source));
end;

procedure TryPaths;
begin
  TDirectory.CreateDirectory('d');
  TFile.WriteAllText('a', 'contents');
  TryCopy('a', 'a');
  TryCopy('a', 'd/../a');
  TryCopy('a', 'b');
  TryCopy('b', 'a');
end;

begin
  TryPaths;
  TFileSystem.Install(TMemoryFileSystem.Create);
  TryPaths;
  TFile.CreateHardLink('hard', 'a');
  TFile.CreateSymLink('soft', 'a');
  TryCopy('a', 'hard');
  TryCopy('a', 'soft');
  TryCopy('soft', 'hard');
  // The files of a directory may be the same ones, too
  TDirectory.CreateDirectory('from');
  TFile.WriteAllText('from/x', 'kept');
  TDirectory.CreateDirectory('to');
  TFile.CreateHardLink('to/x', 'from/x');
  try
    TDirectory.Copy('from', 'to');
  except
    on E: EInOutError do
      WriteLn(E.Message);
  end;
  WriteLn(TFile.ReadAllText('from/x'));
  TFileSystem.Uninstall;
end.
