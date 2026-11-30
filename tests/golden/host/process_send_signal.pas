// puy-test: native-only, test-child
program ProcessSendSignal;

// POSIX accepts named and raw signals, with argument errors for unknown values.
// Windows reports unsupported before inspecting either overload's argument.
uses
  System.SysUtils, Puy.Process, Puy.Signals;

const
  WindowsMessage = 'cannot signal child: signals are not supported on Windows';

procedure CheckSignal(const Command: TCommand; Named: Boolean; Expected: TSignal);
begin
  var Child := Command.Spawn;
  try
    try
      if Named then
        Child.SendSignal(TSignal.sigUsr1)
      else
        Child.SendSignal(15);
      var Status := Child.Wait;
      WriteLn((Status.Kind = TExitKind.Signaled) and (Status.Signal = Expected));
    except
      on E: ENotSupportedException do WriteLn((E.ClassName = 'ENotSupportedException')
        and (E.Message = WindowsMessage));
    end;
  finally
    Child.Kill;
    Child.Wait;
  end;
end;

procedure CheckInvalid(const Send: TProc; const MessageText: string);
begin
  try
    Send;
    WriteLn(False);
  except
    on E: EArgumentException do WriteLn((E.ClassName = 'EArgumentException')
      and (E.Message = 'TChildProcess.SendSignal: ' + MessageText));
    on E: ENotSupportedException do WriteLn((E.ClassName = 'ENotSupportedException')
      and (E.Message = WindowsMessage));
  end;
end;

begin
  var Command := TCommand.Create(GetEnvironmentVariable('PUY_TEST_CHILD')).Arg('sleep=60000');
  CheckSignal(Command, True, TSignal.sigUsr1);
  CheckSignal(Command, False, TSignal.sigTerm);
  var Child := Command.Spawn;
  try
    CheckInvalid(procedure begin Child.SendSignal(TSignal.sigOther); end,
      'sigOther has no signal number');
    CheckInvalid(procedure begin Child.SendSignal(0); end, 'invalid signal number 0');
    CheckInvalid(procedure begin Child.SendSignal(-1); end, 'invalid signal number -1');
    CheckInvalid(procedure begin Child.SendSignal(2147483647); end,
      'invalid signal number 2147483647');
  finally
    Child.Kill;
    Child.Wait;
  end;
end.
