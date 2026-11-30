// puy-test: native-only, test-child
program SignalsChild;

// A watcher of sigChld learns that a child ended; the child's status still comes from Wait.
// Windows has no SIGCHLD: the watcher is accepted and nothing arrives, so the wait ends at its
// deadline there. (The case has no OS host, so it cannot ask which OS it runs on.)
uses
  System.SysUtils, Puy.Process, Puy.Signals, Puy.Tasks;

begin
  var W := TSignals.Watch([TSignal.sigChld]);
  var Child := TCommand.Create(GetEnvironmentVariable('PUY_TEST_CHILD')).Arg('exit=3').Spawn;
  WriteLn(Child.Wait.Code);
  var C := W.Receiving;
  var Chosen := TTask.Select([C, TTask.After(2000)]);
  WriteLn((Chosen = 1) or (C.Value = TSignal.sigChld));
  W.Close;
end.
