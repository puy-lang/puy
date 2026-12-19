// puy-test: memory-limit=64m
program OutOfMemory;

// An allocation inside Rust past the glue's memory limit is the fatal error F0003
// (docs/design/wasm.md 4.10): its text goes to standard error, the run is rejected with exit
// code 101, and what the program wrote before is there.

uses Puy.Crypto;

begin
  WriteLn('before');
  var B := TCryptoRandom.Bytes(100000000);
  WriteLn('not reached ', Length(B));
end.
