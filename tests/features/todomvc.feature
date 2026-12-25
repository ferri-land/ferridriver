Feature: Tasks

  Background:
    Given my task list contains:
      | Buy milk   |
      | Call Ada   |
      | Water rose |

  Scenario: Add a task
    When I fill the "What needs to be done?" field with "Read"
    And I press "Enter"
    Then the last list item in the element ".todo-list" should contain "Read"
    And I should see "4 items left"

  Scenario: Complete a task
    When I check the checkbox in the "Call Ada" list item
    Then I should see "2 items left"
    When I click the "Active" link
    Then I should see "Buy milk"
    But I should not see "Call Ada"
    When I click the "Completed" link
    Then I should see "Call Ada"
    But I should not see "Buy milk"

  Scenario: Delete a task
    When I hover over the "Buy milk" list item
    And I click the "Delete" button in the "Buy milk" list item
    Then I should not see "Buy milk"

  Scenario: Clear completed tasks
    When I check the "Mark all as complete" checkbox
    And I click the "Clear completed" button
    Then I should not see "Buy milk"
    And I should not see "Water rose"

  Scenario: Edit a task
    When I double-click the text "Buy milk"
    And I fill the element ".editing .edit" with "Buy bread"
    And I press "Enter"
    Then I should see "Buy bread"
    But I should not see "Buy milk"
