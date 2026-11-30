program WaitExceptionsScope;

// The exceptions of waits are in System.SysUtils, not built in: without the unit they are not
// declared (docs/spec/stdlib/System.SysUtils/WaitExceptions.md). The name of a runtime warning
// is accepted by {$WARN} without a diagnostic, but switches nothing (docs/spec/directives.md 6).

{$WARN long-host-operation OFF}
{$WARN long-host-operations OFF}

begin
  try
    WriteLn('x');
  except
    on E: ETimeoutError do
      WriteLn(E.Message);
  end;
end.
