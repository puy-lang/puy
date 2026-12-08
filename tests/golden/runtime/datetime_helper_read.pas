program DateTimeHelperRead;

// The helper of TDateTime is in a part of System.SysUtils read when a file writes the name of
// TDateTime, TDate or TTime (docs/spec/collections.md 1.2): this file writes only TTime.

uses
  System.SysUtils;

var
  T: TTime;
begin
  T := 0.75;
  WriteLn(T.Hour, ' ', T.ToString);
end.
