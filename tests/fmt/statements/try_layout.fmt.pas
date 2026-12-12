program TryLayout;
begin
  try
    Run;
    Check;
  except
    on E: EConvertError do WriteLn('bad number');
    on E: Exception do
    begin
      WriteLn(E.Message);
    end;
  else
    WriteLn('other');
  end;
  try
    Run;
  finally
    Cleanup;
  end;
  try
  except
  end;
end.
