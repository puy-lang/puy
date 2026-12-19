// puy-test: memory-limit=64m
program MemoryLimit;

// The glue's memory limit is the process's (docs/spec/web.md 5): `TMemory.Limit` reads it, and a
// Pascal value that would take the usage past the limit less the reserve (an eighth) raises
// EOutOfMemory, which the program catches and goes on.

uses System.SysUtils, Puy.Runtime;

begin
  WriteLn(TMemory.Limit);
  try
    var B: TBytes;
    SetLength(B, 60 * 1024 * 1024);
    WriteLn('not reached ', Length(B));
  except
    on E: EOutOfMemory do
      WriteLn(E.ClassName);
  end;
  WriteLn('still running');
end.
