Feature: Rules
  A rule holds the scenarios that show it.

  Background:
    Given I am on "/example-domain.html"

  Rule: A page has a heading and text
    Scenario: The heading
      Then I should see the "Example Domain" heading

    Scenario Outline: The text "<text>"
      Then I should see "<text>"

      Examples:
        | text             |
        | browser          |
        | More information |

  Rule: A page has a title
    Background:
      Given I go to "/domain-info.html"

    Scenario: The title
      Then the page title should be "Domain information"
