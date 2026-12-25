@smoke
Feature: Tags
  They choose which scenarios run.

  @fast
  Scenario: A fast one
    Given I am on "/example-domain.html"
    Then I should see the "Example Domain" heading

  @slow
  Scenario: A slow one
    Given I am on "/example-domain.html"
    Then the page title should contain "Example"

  @skip
  Scenario: One that is skipped
    Given I am on "https://nonexistent.example.com"
