// puy-test: test-fs, clock=1781000000000000000
program ZipExtractNames;

// Extracting to files refuses the names that could reach outside the directory given
// (spec/stdlib/System.Zip/README.md 7): empty, absolute, with a drive or ":", "\", NUL, an
// empty, "." or ".." part, and on every target the parts Windows changes (a device name, a
// part ending with "." or a space). ExtractAll and ExtractZipFile check every name before they
// write the first entry, so nothing is written; Open and Read still take any name. Every file is
// listed at the end to show nothing was written outside "out".
uses
  System.SysUtils, System.Classes, System.IOUtils, System.Zip;

const
  Unsafe: array[0..22] of string = (
    '../a.txt', '/etc/x', 'C:\x', 'C:x', 'a/../../b', 'a\b', './c', 'a/./c', 'a//b', '',
    'a'#0'b', '/', 'up/../', '..', 'CON', 'a/nul.txt', 'Com1/x', 'lpt9 .log', 'a./b', 'b ',
    'dir. /', 'a/conin$', 'COM².txt'
  );

procedure ShowTree(const Dir: string);
begin
  Write(Dir, ':');
  for var Name in TDirectory.GetFileSystemEntries(Dir, '*', TSearchOption.soAllDirectories) do
    Write(' ', Name);
  WriteLn;
end;

function Archive(const Name: string): TBytesStream;
begin
  Result := TBytesStream.Create;
  var Zip := TZipFile.Create;
  Zip.Open(Result, TZipMode.zmWrite);
  Zip.Add(TEncoding.UTF8.GetBytes('safe'), 'safe.txt');
  Zip.Add(TEncoding.UTF8.GetBytes('bad'), Name);
  Zip.Free;
end;

begin
  for var Name in Unsafe do
  begin
    var Zip := TZipFile.Create;
    Zip.Open(Archive(Name), TZipMode.zmRead);
    var Bytes: TBytes;
    Zip.Read(1, Bytes);
    Write(Zip.FileNames[1].Replace(#0, '<NUL>'), ' (read ', Length(Bytes), '):');
    try
      Zip.ExtractAll('out');
    except
      on E: EZipException do
        Write(' ', E.Message.Replace(#0, '<NUL>'));
    end;
    try
      Zip.Extract(1, 'out', False);
    except
      on E: EZipException do
        Write(' / Extract: EZipException');
    end;
    WriteLn;
    Zip.Free;
  end;
  ShowTree('/work');

  // ExtractZipFile checks the names the same way
  var Stream := Archive('../../../escape.txt');
  TFile.WriteAllBytes('bad.zip', Stream.Bytes);
  try
    TZipFile.ExtractZipFile('bad.zip', 'out');
  except
    on E: EZipException do
      WriteLn(E.Message);
  end;

  // The safe entries of the same archive still extract one at a time
  var Zip := TZipFile.Create;
  Zip.Open('bad.zip', TZipMode.zmRead);
  Zip.Extract('safe.txt', 'out');
  Zip.Free;
  ShowTree('/');
end.
