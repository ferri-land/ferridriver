Feature: Named examples

  Scenario Outline: Visit <url>
    Given I am on "<url>"
    Then the page title should be "<title>"

    Examples: Pages with text
      | url                  | title              |
      | /example-domain.html | Example Domain     |
      | /domain-info.html    | Domain information |

    Examples: Pages with forms
      | url         | title      |
      | /forms.html | Forms test |
