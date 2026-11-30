// Linux reports a size of zero for /proc/self/status even though it has contents.
program ReadAllProc;

uses System.IOUtils;

begin
  WriteLn(Copy(TFile.ReadAllText('/proc/self/status'), 1, 5));
  WriteLn(Length(TFile.ReadAllBytes('/proc/self/status')) > 0);
end.
