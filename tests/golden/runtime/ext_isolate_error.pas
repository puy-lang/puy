// puy-test: test-ext
// An extension can raise EIsolateError by name. No exception crossed an isolate boundary,
// so OriginalClassName is empty.
program ExtIsolateError;

uses Puy.Isolates, TestExt;

begin
  try
    FailIsolate('raised by extension');
  except
    on E: EIsolateError do
      WriteLn(E.ClassName, ': ', E.Message, ' [', E.OriginalClassName, ']');
  end;
end.
