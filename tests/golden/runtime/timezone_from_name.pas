program TimeZoneFromName;

// The zones of the bundled time zone data (TTimeZone.FromName): the offsets, the kinds and the
// conversions around the changes of America/New_York, the abbreviation of the data as the
// display name, a zone that moves by 30 minutes (Australia/Lord_Howe), daylight saving time
// behind standard time (Europe/Dublin's winter), one instance per name, and names the data lacks.

uses
  System.SysUtils, System.DateUtils;

function Stamp(const D: TDateTime): string;
begin
  Result := FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz', D);
end;

procedure ShowLocal(Z: TTimeZone; const L: TDateTime);
begin
  Write(Z.ID, ' ', Stamp(L), ' type ', Ord(Z.GetLocalTimeType(L)));
  try
    var Offset := Round(Z.GetUtcOffset(L).TotalSeconds);
    var OffsetF := Round(Z.GetUtcOffset(L, True).TotalSeconds);
    var Utc := Stamp(Z.ToUniversalTime(L));
    var Name := Z.GetDisplayName(L) + '/' + Z.GetDisplayName(L, True);
    WriteLn(' offset ', Offset, ' ', OffsetF, ' utc ', Utc, ' ', Z.GetAbbreviation(L), ' ', Name);
  except
    on E: ELocalTimeInvalid do
      WriteLn(' ', E.ClassName, ': ', E.Message);
  end;
end;

procedure ShowUtc(Z: TTimeZone; const U: TDateTime);
begin
  WriteLn(Z.ID, ' ', Stamp(U), 'Z -> ', Stamp(Z.ToLocalTime(U)));
end;

begin
  var NewYork := TTimeZone.FromName('America/New_York');
  ShowLocal(NewYork, EncodeDateTime(2026, 1, 15, 12, 0, 0, 0));
  ShowLocal(NewYork, EncodeDateTime(2026, 7, 1, 12, 0, 0, 0));
  ShowLocal(NewYork, EncodeDateTime(2026, 3, 8, 1, 59, 59, 999));
  ShowLocal(NewYork, EncodeDateTime(2026, 3, 8, 2, 30, 0, 0));
  ShowLocal(NewYork, EncodeDateTime(2026, 3, 8, 3, 0, 0, 0));
  ShowLocal(NewYork, EncodeDateTime(2026, 11, 1, 0, 59, 59, 999));
  ShowLocal(NewYork, EncodeDateTime(2026, 11, 1, 1, 30, 0, 0));
  ShowLocal(NewYork, EncodeDateTime(2026, 11, 1, 2, 0, 0, 0));
  ShowUtc(NewYork, EncodeDateTime(2026, 3, 8, 6, 59, 59, 999));
  ShowUtc(NewYork, EncodeDateTime(2026, 3, 8, 7, 0, 0, 0));
  ShowUtc(NewYork, EncodeDateTime(2026, 11, 1, 5, 30, 0, 0));
  ShowUtc(NewYork, EncodeDateTime(2026, 11, 1, 6, 30, 0, 0));
  ShowUtc(NewYork, EncodeDateTime(1950, 7, 1, 12, 0, 0, 0));
  ShowUtc(NewYork, EncodeDateTime(2100, 7, 1, 12, 0, 0, 0));
  WriteLn(NewYork.IsAmbiguousTime(EncodeDateTime(2026, 11, 1, 1, 0, 0, 0)), ' ',
    NewYork.IsInvalidTime(EncodeDateTime(2026, 3, 8, 2, 0, 0, 0)), ' ',
    NewYork.IsDaylightTime(EncodeDateTime(2026, 11, 1, 1, 0, 0, 0), True));

  var LordHowe := TTimeZone.FromName('Australia/Lord_Howe');
  ShowLocal(LordHowe, EncodeDateTime(2026, 1, 15, 12, 0, 0, 0));
  ShowLocal(LordHowe, EncodeDateTime(2026, 7, 1, 12, 0, 0, 0));
  ShowLocal(LordHowe, EncodeDateTime(2026, 4, 5, 1, 45, 0, 0));
  ShowLocal(LordHowe, EncodeDateTime(2026, 10, 4, 2, 15, 0, 0));

  var Dublin := TTimeZone.FromName('Europe/Dublin');
  ShowLocal(Dublin, EncodeDateTime(2026, 1, 15, 12, 0, 0, 0));
  ShowLocal(Dublin, EncodeDateTime(2026, 7, 1, 12, 0, 0, 0));

  var Kolkata := TTimeZone.FromName('Asia/Kolkata');
  ShowLocal(Kolkata, EncodeDateTime(2026, 1, 15, 12, 0, 0, 0));
  ShowLocal(TTimeZone.Utc, EncodeDateTime(2026, 1, 15, 12, 0, 0, 0));

  // One instance per name; a link keeps its own name
  WriteLn(TTimeZone.FromName('America/New_York') = NewYork, ' ', NewYork.Name, ' ',
    NewYork.IsDefault);
  WriteLn(TTimeZone.FromName('Japan').ID, ' ',
    Round(TTimeZone.FromName('Japan').GetUtcOffset(EncodeDate(2026, 1, 1)).TotalSeconds));

  var Zone: TTimeZone;
  WriteLn(TTimeZone.TryFromName('Asia/Tokyo', Zone), ' ', Zone.ID);
  WriteLn(TTimeZone.TryFromName('asia/tokyo', Zone), ' ', Zone = nil);
  WriteLn(TTimeZone.TryFromName('', Zone), ' ', TTimeZone.TryFromName('#host', Zone));
  try
    TTimeZone.FromName('asia/tokyo');
  except
    on E: ETimeZoneNotFound do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    TTimeZone.FromName('Mars/Olympus_Mons');
  except
    on E: ETimeZoneNotFound do
      WriteLn(E.ClassName, ': ', E.Message);
  end;

  var Names := TTimeZone.Names;
  var HasTokyo := False;
  for var N in Names do
    if N = 'Asia/Tokyo' then
      HasTokyo := True;
  WriteLn(Length(Names) > 500, ' ', HasTokyo, ' ', TTimeZone.DataVersion <> '');

  // Conversions with an offset given
  var Nine := TTimeSpan.Create(9, 0, 0);
  WriteLn(Stamp(LocalTimeToUniversal(EncodeDateTime(2026, 1, 1, 3, 0, 0, 0), Nine)));
  WriteLn(Stamp(UniversalTimeToLocal(EncodeDateTime(2026, 1, 1, 20, 0, 0, 0), Nine)));
  WriteLn(Stamp(LocalTimeToUniversal(EncodeDateTime(2026, 1, 1, 3, 0, 0, 0),
    TTimeSpan.Create(-3, -30, 0))));
end.
