class function TJSONParseOptions.Default: TJSONParseOptions;
begin
  Result := System.Default(TJSONParseOptions);
end;

class procedure EJSONParseException.RaiseAt(
  const Reason, Path: string;
  Line, Column: Integer;
  Offset: Int64
);
begin
  var Msg := Reason + ' at line ' + IntToStr(Line) + ', column ' +
      IntToStr(Column);
  if Path <> '' then
    Msg := Msg + ' (path ' + Path + ')';
  var Error := EJSONParseException.Create(Msg);
  Error.FLine := Line;
  Error.FColumn := Column;
  Error.FOffset := Offset;
  Error.FPath := Path;
  raise Error;
end;
