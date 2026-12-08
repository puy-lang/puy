program TzdataDir;

// PUY_TZDATA names the time zones from a directory of TZif files instead of the bundled data
// (docs/design/apps.md 4.3): a zone of the directory is read (version 2 with a POSIX rule after
// its transitions, version 1 with a fixed offset), a zone only the bundled data has is not
// found, a file that is not TZif is reported, a name that leaves the directory is not found,
// Names lists the TZif files outside posix/ and DataVersion is the first line of +VERSION.
// TZ names the current time zone, which is also looked up in the directory.
//
// zones/Puy/Test was made with `zic -b slim` from:
//   Rule Puy 2000 max - Mar lastSun 1:00u 1:00 D
//   Rule Puy 2000 max - Oct lastSun 1:00u 0 S
//   Zone Puy/Test 0:30 - LMT 2000
//                 1:00 Puy P%sT
// zones/Fixed is a version 1 file of one type (+09:00, JST).

uses
  System.SysUtils, System.DateUtils;

procedure Show(Z: TTimeZone; const L: TDateTime);
begin
  WriteLn(Z.ID, ' ', FormatDateTime('yyyy-mm-dd hh:nn', L), ' offset ',
    Round(Z.GetUtcOffset(L).TotalSeconds), ' ', Z.GetDisplayName(L));
end;

procedure TryName(const Name: string);
begin
  try
    WriteLn(TTimeZone.FromName(Name).ID);
  except
    on E: ETimeZoneNotFound do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  var Test := TTimeZone.FromName('Puy/Test');
  Show(Test, EncodeDateTime(1999, 12, 31, 12, 0, 0, 0));
  Show(Test, EncodeDateTime(2026, 1, 15, 12, 0, 0, 0));
  Show(Test, EncodeDateTime(2026, 7, 1, 12, 0, 0, 0));
  Show(TTimeZone.FromName('Fixed'), EncodeDateTime(2026, 7, 1, 12, 0, 0, 0));
  TryName('Asia/Tokyo');
  TryName('Broken');
  TryName('README');
  TryName('../zones/Fixed');
  TryName('puy/test');
  var Zone: TTimeZone;
  WriteLn(TTimeZone.TryFromName('Asia/Tokyo', Zone), ' ', TTimeZone.TryFromName('Broken', Zone), ' ',
    Zone = nil);
  WriteLn(string.Join(',', TTimeZone.Names));
  WriteLn(TTimeZone.DataVersion);
  WriteLn(TTimeZone.Local.ID, ' ', TTimeZone.Local = Test);
end.
