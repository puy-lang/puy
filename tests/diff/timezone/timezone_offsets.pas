program TimeZoneOffsets;

// TTimeZone's abbreviations (GMT, GMT+hh, GMT+hh:mm from the offset, seconds cut), the
// exception of a skipped local time, and which call of DoGetOffsetsAndType each part of
// ToLocalTime comes from (standard time of the call at the UTC digits, daylight saving time of
// the call at the local time).

uses
  System.SysUtils, System.DateUtils, System.TimeSpan;

type
  TSetZone = class(TTimeZone)
  protected
    procedure DoGetOffsetsAndType(const ADateTime: TDateTime; out AOffset, ADstSave: Int64;
      out AType: TLocalTimeType); override;
    function DoGetDisplayName(const ADateTime: TDateTime; const ForceDaylight: Boolean): string;
      override;
    function DoGetID: string; override;
  end;

var
  Split: Boolean;
  Off, Dst: Int64;
  Kind: TLocalTimeType;

procedure TSetZone.DoGetOffsetsAndType(const ADateTime: TDateTime; out AOffset,
  ADstSave: Int64; out AType: TLocalTimeType);
begin
  if not Split then
  begin
    AOffset := Off;
    ADstSave := Dst;
    AType := Kind;
  end
  else if ADateTime < EncodeDate(2026, 6, 1) then
  begin
    AOffset := 36000;
    ADstSave := 0;
    AType := TLocalTimeType.lttStandard;
  end
  else
  begin
    AOffset := 0;
    ADstSave := 1800;
    AType := TLocalTimeType.lttDaylight;
  end;
end;

function TSetZone.DoGetDisplayName(const ADateTime: TDateTime;
  const ForceDaylight: Boolean): string;
begin
  Result := 'Set';
end;

function TSetZone.DoGetID: string;
begin
  Result := '';
end;

procedure Show(Z: TTimeZone; O, D: Int64; K: TLocalTimeType);
var
  S: string;
  T: TDateTime;
begin
  Off := O;
  Dst := D;
  Kind := K;
  T := EncodeDate(2026, 1, 1);
  try
    S := Z.GetAbbreviation(T) + ' ' + Z.GetAbbreviation(T, True) + ' ' +
      IntToStr(Round(Z.GetUtcOffset(T).TotalSeconds)) + ' ' +
      FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz', Z.ToUniversalTime(T));
    WriteLn(O, ' ', D, ' ', Ord(K), ' ', S);
  except
    on E: Exception do
      WriteLn(O, ' ', D, ' ', Ord(K), ' ', E.ClassName, ' < ', E.ClassParent.ClassName);
  end;
end;

procedure ShowUtc(Z: TTimeZone; const U: TDateTime);
var
  S: string;
begin
  S := FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz', Z.ToLocalTime(U));
  WriteLn(FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz', U), ' -> ', S);
end;

var
  Z: TTimeZone;

begin
  Z := TSetZone.Create;
  Split := False;
  Show(Z, 0, 0, TLocalTimeType.lttStandard);
  Show(Z, 3600, 0, TLocalTimeType.lttStandard);
  Show(Z, 19800, 0, TLocalTimeType.lttStandard);
  Show(Z, 20700, 0, TLocalTimeType.lttStandard);
  Show(Z, -12600, 0, TLocalTimeType.lttStandard);
  Show(Z, 50400, 0, TLocalTimeType.lttStandard);
  Show(Z, 19830, 0, TLocalTimeType.lttStandard);
  Show(Z, -1, 0, TLocalTimeType.lttStandard);
  Show(Z, -18000, 3600, TLocalTimeType.lttDaylight);
  Show(Z, -18000, 3600, TLocalTimeType.lttStandard);
  Show(Z, -18000, 1800, TLocalTimeType.lttAmbiguous);
  Show(Z, 0, -3600, TLocalTimeType.lttDaylight);
  Show(Z, 0, 3600, TLocalTimeType.lttInvalid);
  Split := True;
  ShowUtc(Z, EncodeDateTime(2026, 5, 31, 20, 0, 0, 0));
  ShowUtc(Z, EncodeDateTime(2026, 6, 1, 1, 0, 0, 0));
  Z.Free;
end.
