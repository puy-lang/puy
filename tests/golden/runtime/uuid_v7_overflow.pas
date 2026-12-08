// puy-test: random=-1
program UuidV7Overflow;

// When the 74 bits after the time of a version 7 UUID overflow within one millisecond, NewV7 moves
// the time on by 1 millisecond and takes new random bits (stdlib/Puy.Uuid/README.md 4). The source
// of random numbers gives only 1 bits, so the first UUID holds the largest 74 bits and each next
// one overflows.

uses
  System.SysUtils, Puy.Testing, Puy.Uuid;

begin
  TTestClock.Freeze(TInstant.Parse('2026-12-04T05:06:07.250Z'));
  for var I := 1 to 3 do
  begin
    var G := TUuid.NewV7;
    WriteLn(TUuid.ToString(G), ' time ', TUuid.Timestamp(G).ToString);
  end;
  // The clock catches up with the last time: the same millisecond again, so the 74 bits overflow
  // once more
  TTestClock.Advance(2);
  var G := TUuid.NewV7;
  WriteLn(TUuid.ToString(G), ' time ', TUuid.Timestamp(G).ToString);
end.
