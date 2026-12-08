const
  SqliteBusy = 5;
  SqliteCantOpen = 14;
  SqliteConstraint = 19;
  SqliteNotADb = 26;

// The exception of SQLite's error: the class of Puy.Data that fits the primary code, else
// ESqliteError.
function SqliteException(const Msg: string; Code, ExtendedCode: Integer): Exception;
begin
  case Code of
    SqliteConstraint:
      begin
        var E := ESqliteConstraintError.Create(Msg);
        E.FCode := Code;
        E.FExtendedCode := ExtendedCode;
        Result := E;
      end;
    SqliteBusy:
      begin
        var E := ESqliteBusyError.Create(Msg);
        E.FCode := Code;
        E.FExtendedCode := ExtendedCode;
        Result := E;
      end;
    SqliteCantOpen, SqliteNotADb:
      begin
        var E := ESqliteConnectionError.Create(Msg);
        E.FCode := Code;
        E.FExtendedCode := ExtendedCode;
        Result := E;
      end;
  else
    var E := ESqliteError.Create(Msg);
    E.FCode := Code;
    E.FExtendedCode := ExtendedCode;
    Result := E;
  end;
end;

// Raises the error of an operation of the native connection, if it failed.
procedure SqliteCheck(const R: TSqliteNativeResult);
begin
  if R.Code <> 0 then
    raise SqliteException(R.Message, R.Code, R.ExtendedCode);
end;
