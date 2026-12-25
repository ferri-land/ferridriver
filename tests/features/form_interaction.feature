Feature: Typing

  Background:
    Given I am on "/todomvc.html"

  Scenario: Type key by key
    When I type "Hello World" into the "What needs to be done?" field
    And I press "Enter"
    Then I should see "Hello World" in the list

  Scenario: Clear and fill again
    When I fill the "What needs to be done?" field with "First thought"
    And I clear the "What needs to be done?" field
    Then the "What needs to be done?" field should be empty
    When I fill the "What needs to be done?" field with "Second thought"
    And I press "Enter" in the "What needs to be done?" field
    Then I should see "Second thought" in the list
    But I should not see "First thought"
