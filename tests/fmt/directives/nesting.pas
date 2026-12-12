program Nesting;
begin
  Init;
{$IFDEF DEBUG}
  Trace('start');
      {$IFDEF PUY}
  Trace('puy');
    {$ELSE}
  Trace('other');
      Trace('read again');
      {$ENDIF}
 {$ENDIF} // end of debug
  Run;
end.
