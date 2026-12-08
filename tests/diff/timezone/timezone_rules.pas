program TimeZoneRules;

// TTimeZone's members on a zone that derives from it with a fixed rule (standard time -05:00,
// daylight saving time +1:00 from 2026-03-08 03:00 to 2026-11-01 01:00, the skipped hour
// 02:00-03:00 and the hour 01:00-02:00 that happens twice), including the skipped and the
// repeated local times. Calls counts the calls of DoGetOffsetsAndType each member makes.

uses
  System.SysUtils, System.DateUtils, System.TimeSpan;

type
  TRuleZone = class(TTimeZone)
  protected
    procedure DoGetOffsetsAndType(const ADateTime: TDateTime; out AOffset, ADstSave: Int64;
      out AType: TLocalTimeType); override;
    function DoGetDisplayName(const ADateTime: TDateTime; const ForceDaylight: Boolean): string;
      override;
    function DoGetID: string; override;
  end;

var
  Calls: Integer;
  Asked: string;

function Stamp(const D: TDateTime): string;
begin
  Result := FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz', D);
end;

procedure TRuleZone.DoGetOffsetsAndType(const ADateTime: TDateTime; out AOffset,
  ADstSave: Int64; out AType: TLocalTimeType);
begin
  Calls := Calls + 1;
  Asked := Asked + ' ' + Stamp(ADateTime);
  AOffset := -18000;
  ADstSave := 3600;
  if (ADateTime >= EncodeDateTime(2026, 3, 8, 2, 0, 0, 0)) and
    (ADateTime < EncodeDateTime(2026, 3, 8, 3, 0, 0, 0)) then
    AType := TLocalTimeType.lttInvalid
  else if (ADateTime >= EncodeDateTime(2026, 3, 8, 3, 0, 0, 0)) and
    (ADateTime < EncodeDateTime(2026, 11, 1, 1, 0, 0, 0)) then
    AType := TLocalTimeType.lttDaylight
  else if (ADateTime >= EncodeDateTime(2026, 11, 1, 1, 0, 0, 0)) and
    (ADateTime < EncodeDateTime(2026, 11, 1, 2, 0, 0, 0)) then
    AType := TLocalTimeType.lttAmbiguous
  else
  begin
    AType := TLocalTimeType.lttStandard;
    ADstSave := 0;
  end;
end;

function TRuleZone.DoGetDisplayName(const ADateTime: TDateTime;
  const ForceDaylight: Boolean): string;
begin
  if ForceDaylight then
    Result := 'Rule Daylight ' + Stamp(ADateTime)
  else
    Result := 'Rule Time ' + Stamp(ADateTime);
end;

function TRuleZone.DoGetID: string;
begin
  Result := 'Rule/Zone';
end;

procedure Show(const What, Value: string);
begin
  WriteLn(' ', What, ' ', Value, ' (', Calls, ')');
  Calls := 0;
end;

procedure ShowError(const What: string; E: Exception);
begin
  WriteLn(' ', What, ' raises ', E.ClassName, ' (', Calls, ')');
  Calls := 0;
end;

procedure ShowLocal(Z: TTimeZone; const L: TDateTime);
var
  S: string;
begin
  WriteLn('local ', Stamp(L));
  Calls := 0;
  S := IntToStr(Ord(Z.GetLocalTimeType(L)));
  Show('type', S);
  S := BoolToStr(Z.IsStandardTime(L), True) + ' ' + BoolToStr(Z.IsStandardTime(L, True), True);
  Show('standard', S);
  S := BoolToStr(Z.IsDaylightTime(L), True) + ' ' + BoolToStr(Z.IsDaylightTime(L, True), True);
  Show('daylight', S);
  S := BoolToStr(Z.IsAmbiguousTime(L), True) + ' ' + BoolToStr(Z.IsInvalidTime(L), True);
  Show('ambiguous invalid', S);
  try
    S := IntToStr(Round(Z.GetUtcOffset(L).TotalSeconds)) + ' ' +
      IntToStr(Round(Z.GetUtcOffset(L, True).TotalSeconds));
    Show('offset', S);
  except
    on E: Exception do ShowError('offset', E);
  end;
  try
    S := Stamp(Z.ToUniversalTime(L)) + ' ' + Stamp(Z.ToUniversalTime(L, True));
    Show('utc', S);
  except
    on E: Exception do ShowError('utc', E);
  end;
  try
    S := Z.GetAbbreviation(L) + ' ' + Z.GetAbbreviation(L, True);
    Show('abbreviation', S);
  except
    on E: Exception do ShowError('abbreviation', E);
  end;
  try
    S := Z.GetDisplayName(L) + ' / ' + Z.GetDisplayName(L, True);
    Show('name', S);
  except
    on E: Exception do ShowError('name', E);
  end;
end;

procedure ShowUtc(Z: TTimeZone; const U: TDateTime);
var
  S: string;
begin
  Asked := '';
  S := Stamp(Z.ToLocalTime(U));
  WriteLn('utc ', Stamp(U), ' -> ', S, ' asked', Asked);
end;

var
  Z: TTimeZone;

begin
  Z := TRuleZone.Create;
  WriteLn('id ', Z.ID);
  ShowLocal(Z, EncodeDateTime(2026, 1, 15, 12, 0, 0, 0));
  ShowLocal(Z, EncodeDateTime(2026, 7, 1, 12, 0, 0, 0));
  ShowLocal(Z, EncodeDateTime(2026, 3, 8, 1, 59, 59, 999));
  ShowLocal(Z, EncodeDateTime(2026, 3, 8, 2, 30, 0, 0));
  ShowLocal(Z, EncodeDateTime(2026, 3, 8, 3, 0, 0, 0));
  ShowLocal(Z, EncodeDateTime(2026, 11, 1, 0, 59, 59, 999));
  ShowLocal(Z, EncodeDateTime(2026, 11, 1, 1, 30, 0, 0));
  ShowLocal(Z, EncodeDateTime(2026, 11, 1, 2, 0, 0, 0));
  ShowUtc(Z, EncodeDateTime(2026, 1, 15, 17, 0, 0, 0));
  ShowUtc(Z, EncodeDateTime(2026, 3, 8, 6, 59, 59, 999));
  ShowUtc(Z, EncodeDateTime(2026, 3, 8, 7, 0, 0, 0));
  ShowUtc(Z, EncodeDateTime(2026, 3, 8, 7, 30, 0, 0));
  ShowUtc(Z, EncodeDateTime(2026, 7, 1, 16, 0, 0, 0));
  ShowUtc(Z, EncodeDateTime(2026, 11, 1, 5, 30, 0, 0));
  ShowUtc(Z, EncodeDateTime(2026, 11, 1, 5, 59, 59, 999));
  ShowUtc(Z, EncodeDateTime(2026, 11, 1, 6, 0, 0, 0));
  ShowUtc(Z, EncodeDateTime(2026, 11, 1, 6, 30, 0, 0));
  ShowUtc(Z, EncodeDateTime(2026, 11, 1, 7, 0, 0, 0));
  Z.Free;
end.
