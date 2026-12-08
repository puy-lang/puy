// puy-test: random=1234567890123
program UuidGenerate;

// Making UUIDs (stdlib/Puy.Uuid/README.md 4): NewV4 sets the version 4 and the variant bits;
// NewV7 puts the time of the stopped virtual clock in the first 48 bits, keeps 1,000 UUIDs made
// in one millisecond in order, takes the new time when the clock moves on and keeps the last time
// (and the order) when the clock goes back. The source of random numbers repeats one value, so
// the values are known.

uses
  System.SysUtils, Puy.Testing, Puy.Uuid;

// The variant: the high 2 bits of D4[0]
function Variant(const G: TGUID): Integer;
begin
  Result := G.D4[0] shr 6;
end;

procedure Show(const Title: string; const G: TGUID);
begin
  Write(Title, ': ', TUuid.ToString(G), ' version ', TUuid.Version(G), ' variant ', Variant(G));
  if TUuid.Version(G) = 7 then
    Write(' time ', TUuid.Timestamp(G).ToString);
  WriteLn;
end;

var
  Last: TGUID;

// Makes a version 7 UUID and tells whether it comes after the last one
function Next(const Title: string): TGUID;
begin
  Result := TUuid.NewV7;
  Show(Title, Result);
  WriteLn('  after the last: ', TUuid.ToString(Result) > TUuid.ToString(Last));
  Last := Result;
end;

begin
  Show('v4', TUuid.NewV4);
  Show('v4 again', TUuid.NewV4);

  TTestClock.Freeze(TInstant.Parse('2026-12-04T05:06:07.250Z'));
  Last := TUuid.&Nil;
  Next('v7 first');
  Next('v7 same millisecond');

  // 1,000 in the same millisecond, each after the one before
  var InOrder := True;
  var SameTime := True;
  for var I := 1 to 1000 do
  begin
    var G := TUuid.NewV7;
    if not (TUuid.ToString(G) > TUuid.ToString(Last)) then
      InOrder := False;
    if TUuid.Timestamp(G) <> TInstant.Now then
      SameTime := False;
    if (TUuid.Version(G) <> 7) or (Variant(G) <> 2) then
      InOrder := False;
    Last := G;
  end;
  WriteLn('1000 in one millisecond: in order ', InOrder, ', time of the clock ', SameTime);
  Show('v7 1000th', Last);

  // The clock moves on: the new time and new random bits
  TTestClock.Advance(5);
  Next('v7 after 5 ms');

  // The clock goes back: the last time, still in order
  TTestClock.SetNow(TInstant.Parse('2026-12-04T05:06:06Z'));
  Next('v7 after the clock went back');
  Next('v7 again');

  // Past the last time again: the new time
  TTestClock.SetNow(TInstant.Parse('2026-12-04T05:06:08Z'));
  Next('v7 at the next second');
end.
