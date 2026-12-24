type
  // A template that cannot be read or rendered. Line and Column (from 1, in UTF-16 code units)
  // are 0 when the error has no place in a template.
  ETemplateError = class(Exception)
  private
    FTemplateName: string;
    FLine: Integer;
    FColumn: Integer;
  public
    constructor Create(const Reason, ATemplateName: string; ALine, AColumn: Integer);
    property TemplateName: string read FTemplateName;
    property Line: Integer read FLine;
    property Column: Integer read FColumn;
  end;

  // The text of a template breaks the syntax: raised when it is loaded.
  ETemplateSyntaxError = class(ETemplateError)
  end;

  // No loader has the template.
  ETemplateNotFound = class(ETemplateError)
  end;
