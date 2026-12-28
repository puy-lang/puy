// puy-test: test-ext, test-fs=slow, clock=0
program ExtBytesWhileWritten;

// An extension reads an array of bytes while a write to a file has it lent
// (design/host-interface.md 3.9): what the array holds, before and after a change that leaves the
// write the old bytes.

uses
  System.SysUtils, System.IOUtils, Puy.Tasks, TestExt;

var
  Data: TBytes;

begin
  SetLength(Data, 8192);
  Data[0] := 1;
  Data[8191] := 2;
  var T := TTask.Future(procedure begin TFile.WriteAllBytes('a.bin', Data); end);
  Sleep(1);
  WriteLn(Checksum(Data));
  WriteLn(T.IsDone);
  Data[1] := 10;
  WriteLn(Checksum(Data));
  TDirectory.CreateDirectory('/gate1');
  T.Wait;
  WriteLn(Checksum(Data), ' ', Checksum(TFile.ReadAllBytes('a.bin')));
end.
