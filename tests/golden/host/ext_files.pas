// puy-test: test-ext, test-fs, clock=100
program ExtFiles;

// The files of an extension (ctx.files; docs/spec/extensions.md 5.11) are those of the file
// system the program installed, or else of the host: every operation, first on the host's and then
// on one in memory, neither of which sees the files of the other.

uses
  System.SysUtils, System.IOUtils, Puy.Testing, TestExt.Files;

procedure UseAll(const Where: string);
begin
  WriteLn('-- ', Where);
  ForceDirectories('box');
  WriteLn(Tour('box/tour'));
  WriteLn(Describe('box/tour', True));
  WriteLn(Arrange('box'));
  WriteLn(Entries('box'), ' | ', Entries('box/deep'), ' | [', Entries('box/deep/er'), ']');
  WriteLn(Describe('box/c', False));
  Save('box/data', [1, 2, 3]);
  Save('box/data', [4, 5]);
  WriteLn(Length(Load('box/data')), ' ', TFile.ReadAllBytes('box/data')[1]);
  Save('box/none', []);
  WriteLn(Length(Load('box/none')));

  // More than is read at a time
  var Big: TBytes;
  SetLength(Big, 3000000);
  for var I := 0 to High(Big) do
    Big[I] := Byte(I * 7 mod 251);
  Save('box/big', Big);
  var Same := Load('box/big');
  WriteLn(Length(Same), ' ', Same[2999999] = Big[2999999], ' ', Same[1048576] = Big[1048576]);
end;

begin
  UseAll('host');
  TFile.WriteAllText('only', 'host');
  TFileSystem.Install(TMemoryFileSystem.Create);
  UseAll('installed');
  WriteLn(OpenKind('only'));
  Save('other', [1]);
  TFileSystem.Uninstall;
  WriteLn(OpenKind('only'), ' ', OpenKind('other'));
end.
