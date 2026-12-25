Feature: TodoMVC

  Background:
    Given I am on "https://demo.playwright.dev/todomvc/#/"

  Scenario: Add and complete a task
    When I fill the "What needs to be done?" field with "Write BDD tests"
    And I press "Enter"
    Then I should see the "Write BDD tests" list item
    When I check the checkbox in the "Write BDD tests" list item
    Then the checkbox in the "Write BDD tests" list item should be checked

  @skip
  Scenario: Skipped scenario
    When I fill the "What needs to be done?" field with "This is skipped"
