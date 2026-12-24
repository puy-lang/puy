// puy-test: memory-limit=64m
program ProcessStuckFatal;

// A fatal error of the runtime rejects the run at once, though nobody reads the stream of its
// output, which has not taken all (docs/spec/web.md 4.1).

uses Puy.Crypto, Puy.Tasks, System.SysUtils;

begin
  Write(StringOfChar('x', 300000));
  var Writer := TTask.Future(
    procedure
    begin
      Write(StringOfChar('y', 300000));
    end
  );
  Sleep(20);
  var B := TCryptoRandom.Bytes(100000000);
  WriteLn('not reached ', Length(B));
  Writer.Wait;
end.
