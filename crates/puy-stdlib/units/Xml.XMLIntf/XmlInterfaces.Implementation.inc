constructor EXMLDocError.Create(const Msg: string; ALine: Integer; AColumn: Integer);
begin
  inherited Create(Msg);
  FLine := ALine;
  FColumn := AColumn;
end;
