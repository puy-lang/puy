// puy-test: clock=1795178096789123456, tz-offset=32400
program DateTimeHelperClock;

// TDateTime.Now and TDateTime.Today are Now and Date: the host's clock in the local time (here
// UTC+9), to the millisecond.

uses
  System.SysUtils;

begin
  WriteLn(TDateTime.Now.ToString, ' ', TDateTime.Now = Now);
  WriteLn(TDateTime.Today.ToString, ' ', TDateTime.Today = Date);
end.
