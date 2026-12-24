{ ETemplateError }

function TemplateErrorText(const Reason, Name: string; Line, Column: Integer): string;
begin
  Result := Reason;
  if Line > 0 then
    Result := Result + ' at line ' + IntToStr(Line) + ', column ' + IntToStr(Column);
  if (Line > 0) and (Name <> '') then
    Result := Result + ' of `' + Name + '`';
end;

constructor ETemplateError.Create(const Reason, ATemplateName: string; ALine, AColumn: Integer);
begin
  inherited Create(TemplateErrorText(Reason, ATemplateName, ALine, AColumn));
  FTemplateName := ATemplateName;
  FLine := ALine;
  FColumn := AColumn;
end;
