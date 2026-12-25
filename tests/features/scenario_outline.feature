Feature: Scenario outlines

  Scenario Outline: <page> has the title "<title>"
    Given I am on "<page>"
    Then the page title should be "<title>"

    Examples:
      | page                 | title          |
      | /example-domain.html | Example Domain |
      | /counter.html        | Counter        |

  Scenario Outline: Fill the field for <what>
    Given I am on "/forms.html"
    When I fill the "<label>" field with "<value>"
    Then the "<label>" field should have the value "<value>"

    Examples:
      | what       | label | value            |
      | an address | Email | jane@example.com |
      | a number   | Phone | +1 555 0100      |
