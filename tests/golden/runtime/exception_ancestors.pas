program ExceptionAncestors;

// Exception has a later built-in parent. Both class queries and TValue casts
// must follow that link for built-in and user-defined exceptions.
uses System.SysUtils;

type
  TEC = class of Exception;
  ECustom = class(EConvertError);
  TOther = class end;

procedure CheckArgs(const V: array of const; Expected: Exception);
begin
  Writeln(V[0].AsObject = Expected);
end;

var
  E: EConvertError;
begin
  Writeln(Exception.InheritsFrom(TObject), ' ', Exception.InheritsFrom(TRefObject));
  Writeln(EConvertError.InheritsFrom(TObject), ' ', EConvertError.InheritsFrom(TRefObject));
  Writeln(ECustom.InheritsFrom(TObject), ' ', ECustom.InheritsFrom(TRefObject),
    ' ', ECustom.InheritsFrom(TOther));
  E := EConvertError.Create('test');
  Writeln(TValue.From<Exception>(E).AsObject = E);
  CheckArgs([E], E);
  Writeln(TValue.From<TEC>(EConvertError).AsType<TClass> = EConvertError);
  Writeln(TValue.From<EConvertError>(E).AsType<Exception> = E);
end.
